import { screen } from "@testing-library/react";
import { parse as parseToml } from "smol-toml";
import { toast } from "sonner";
import { describe, expect, it, vi } from "vitest";
import { providerPresets } from "@/config/claudeProviderPresets";
import type { ProviderMeta } from "@/types";
import { setLiveProviderIds } from "../msw/state";
import {
  byId,
  changeValue,
  clickSubmit,
  confirmSoftIssues,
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

// ProviderForm keys Claude presets by their index among the visible ones.
const claudePresetId = (name: string) => {
  const index = providerPresets
    .filter((preset) => !preset.hidden)
    .findIndex((preset) => preset.name === name);
  return `claude-${index}`;
};

describe("ProviderForm submit payloads", () => {
  describe("claude", () => {
    it("custom: writes the key and base URL into env and applies the common config", async () => {
      const { container, user, onSubmit, waitForReady } = renderProviderForm({
        appId: "claude",
      });
      await waitForReady();

      changeValue(nameInput(container), "  My Relay  ");
      changeValue(byId(container, "apiKey"), "sk-claude");
      changeValue(byId(container, "baseUrl"), "https://relay.example.com");
      await clickSubmit(user);

      const { payload, settings } = await getSubmittedPayload(onSubmit);
      expect(payload.name).toBe("My Relay");
      expect(payload.presetId).toBeUndefined();
      expect(settings).toEqual({
        env: {
          ANTHROPIC_AUTH_TOKEN: "sk-claude",
          ANTHROPIC_BASE_URL: "https://relay.example.com",
        },
        includeCoAuthoredBy: false,
      });
      expect(payload.meta).toEqual({
        commonConfigEnabled: true,
        endpointAutoSelect: true,
        apiFormat: "anthropic",
      });
    });

    it("partner preset: records the preset and its auth field", async () => {
      const { container, user, onSubmit, waitForReady } = renderProviderForm({
        appId: "claude",
      });
      await waitForReady();

      await user.click(screen.getByRole("button", { name: /PatewayAI/ }));
      changeValue(byId(container, "apiKey"), "sk-pateway");
      await clickSubmit(user);

      const { payload, settings } = await getSubmittedPayload(onSubmit);
      expect(payload).toMatchObject({
        name: "PatewayAI",
        websiteUrl: "https://pateway.ai",
        icon: "pateway",
        presetId: claudePresetId("PatewayAI"),
        presetCategory: "third_party",
        isPartner: true,
      });
      expect(settings.env).toEqual({
        ANTHROPIC_BASE_URL: "https://api.pateway.ai",
        ANTHROPIC_API_KEY: "sk-pateway",
      });
      // The partner flags must live in meta: AddProviderDialog drops the
      // top-level isPartner.
      expect(payload.meta).toEqual({
        isPartner: true,
        partnerPromotionKey: "patewayai",
        commonConfigEnabled: true,
        endpointAutoSelect: true,
        apiFormat: "anthropic",
        apiKeyField: "ANTHROPIC_API_KEY",
      });
    });

    it("partner preset with custom endpoints: saves both in meta", async () => {
      const { container, user, onSubmit, waitForReady } = renderProviderForm({
        appId: "claude",
      });
      await waitForReady();

      await user.click(screen.getByRole("button", { name: /PatewayAI/ }));
      changeValue(byId(container, "apiKey"), "sk-pateway");
      await user.click(
        screen.getByRole("button", {
          name: /providerForm\.manageAndTest|管理和测速/,
        }),
      );
      await user.type(
        screen.getByPlaceholderText("endpointTest.addEndpointPlaceholder"),
        "https://mirror.example.com{Enter}",
      );
      await user.click(screen.getByRole("button", { name: "common.save" }));
      await clickSubmit(user);

      const { payload, settings } = await getSubmittedPayload(onSubmit);
      expect(settings.env.ANTHROPIC_BASE_URL).toBe("https://api.pateway.ai");
      expect(payload.meta).toMatchObject({
        isPartner: true,
        partnerPromotionKey: "patewayai",
        custom_endpoints: {
          "https://mirror.example.com": {
            url: "https://mirror.example.com",
            addedAt: expect.any(Number),
          },
        },
      });
      expect(Object.keys(payload.meta?.custom_endpoints ?? {})).toEqual([
        "https://mirror.example.com",
      ]);
    });

    it("non-partner preset: adds no partner keys", async () => {
      const { container, user, onSubmit, waitForReady } = renderProviderForm({
        appId: "claude",
      });
      await waitForReady();

      await user.click(screen.getByRole("button", { name: /DeepSeek/ }));
      changeValue(byId(container, "apiKey"), "sk-deepseek");
      await clickSubmit(user);

      const { payload } = await getSubmittedPayload(onSubmit);
      expect(payload.presetId).toBe(claudePresetId("DeepSeek"));
      expect(payload.isPartner).toBeUndefined();
      expect(payload.meta).not.toHaveProperty("isPartner");
      expect(payload.meta).not.toHaveProperty("partnerPromotionKey");
    });

    it("edit: keeps existing meta keys the form does not manage", async () => {
      const existingMeta = {
        custom_endpoints: {
          "https://old.example.com": {
            url: "https://old.example.com",
            addedAt: 1,
          },
        },
        isPartner: true,
        partnerPromotionKey: "patewayai",
        promptCacheKey: "cache-key",
        commonConfigEnabled: false,
        endpointAutoSelect: false,
        costMultiplier: "1.5",
      };
      const settingsConfig = {
        env: {
          ANTHROPIC_AUTH_TOKEN: "sk-old",
          ANTHROPIC_BASE_URL: "https://old.example.com",
        },
      };
      const { container, user, onSubmit, waitForReady } = renderProviderForm({
        appId: "claude",
        providerId: "claude-existing",
        initialData: {
          name: "Existing",
          websiteUrl: "https://old.example.com",
          settingsConfig,
          category: "third_party",
          meta: existingMeta,
        },
      });
      await waitForReady();

      changeValue(nameInput(container), "Renamed");
      await clickSubmit(user);

      const { payload, settings } = await getSubmittedPayload(onSubmit);
      expect(payload.name).toBe("Renamed");
      expect(payload.presetId).toBeUndefined();
      expect(settings).toEqual(settingsConfig);
      expect(payload.meta).toEqual({
        ...existingMeta,
        apiFormat: "anthropic",
      });
    });
  });

  describe("spend limits", () => {
    const claudeSettings = {
      env: {
        ANTHROPIC_AUTH_TOKEN: "sk-old",
        ANTHROPIC_BASE_URL: "https://old.example.com",
      },
    };
    const renderClaudeEdit = (meta: ProviderMeta) =>
      renderProviderForm({
        appId: "claude",
        providerId: "claude-existing",
        initialData: {
          name: "Existing",
          settingsConfig: claudeSettings,
          category: "third_party",
          meta,
        },
      });
    // What the backend receives: undefined keys are dropped by JSON.
    const serializedMeta = (meta: ProviderMeta | undefined) =>
      JSON.parse(JSON.stringify(meta ?? {})) as Record<string, unknown>;

    it("new provider: saves the entered daily and monthly limits", async () => {
      const { container, user, onSubmit, waitForReady } = renderProviderForm({
        appId: "claude",
      });
      await waitForReady();

      changeValue(nameInput(container), "Limited Relay");
      changeValue(byId(container, "apiKey"), "sk-claude");
      changeValue(byId(container, "baseUrl"), "https://relay.example.com");
      changeValue(byId(container, "spend-limit-daily"), "5");
      changeValue(byId(container, "spend-limit-monthly"), " 100 ");
      await clickSubmit(user);

      const { payload } = await getSubmittedPayload(onSubmit);
      expect(serializedMeta(payload.meta)).toEqual({
        commonConfigEnabled: true,
        endpointAutoSelect: true,
        apiFormat: "anthropic",
        limitDailyUsd: "5",
        limitMonthlyUsd: "100",
      });
    });

    it("edit: shows the stored limits", async () => {
      const { container, waitForReady } = renderClaudeEdit({
        limitDailyUsd: "5",
        limitMonthlyUsd: "100",
      });
      await waitForReady();

      expect(byId(container, "spend-limit-daily")).toHaveValue("5");
      expect(byId(container, "spend-limit-monthly")).toHaveValue("100");
    });

    it("edit: clearing a limit removes its key and keeps the other meta", async () => {
      const existingMeta: ProviderMeta = {
        custom_endpoints: {
          "https://old.example.com": {
            url: "https://old.example.com",
            addedAt: 1,
          },
        },
        costMultiplier: "2",
        apiFormat: "openai_chat",
        limitDailyUsd: "3",
      };
      const { container, user, onSubmit, waitForReady } =
        renderClaudeEdit(existingMeta);
      await waitForReady();

      changeValue(byId(container, "spend-limit-monthly"), "50");
      changeValue(byId(container, "spend-limit-daily"), "");
      await clickSubmit(user);

      const { payload } = await getSubmittedPayload(onSubmit);
      const meta = serializedMeta(payload.meta);
      expect(meta).not.toHaveProperty("limitDailyUsd");
      expect(meta).toMatchObject({
        custom_endpoints: existingMeta.custom_endpoints,
        costMultiplier: "2",
        apiFormat: "openai_chat",
        limitMonthlyUsd: "50",
      });
    });

    it.each(["abc", "-1"])(
      "invalid limit %j: blocks the save",
      async (limit) => {
        const { container, user, onSubmit, waitForReady } = renderClaudeEdit({
          costMultiplier: "2",
        });
        await waitForReady();

        changeValue(byId(container, "spend-limit-daily"), limit);
        await clickSubmit(user);

        expect(toast.error).toHaveBeenCalledWith("消费限额必须为非负数");
        expect(onSubmit).not.toHaveBeenCalled();
      },
    );

    it.each(["codex", "gemini"] as const)(
      "%s: offers the limit inputs",
      async (appId) => {
        const { container, waitForReady } = renderProviderForm({ appId });
        await waitForReady();

        expect(byId(container, "spend-limit-daily")).toHaveValue("");
        expect(byId(container, "spend-limit-monthly")).toHaveValue("");
      },
    );

    it.each(["opencode", "openclaw", "hermes"] as const)(
      "%s: has no limit inputs",
      async (appId) => {
        const { container, waitForReady } = renderProviderForm({ appId });
        await waitForReady();

        expect(
          container.querySelector('[id="spend-limit-daily"]'),
        ).not.toBeInTheDocument();
      },
    );
  });

  describe("codex", () => {
    it("custom: writes the key into auth and keeps wire_api = responses", async () => {
      const { container, user, onSubmit, waitForReady } = renderProviderForm({
        appId: "codex",
      });
      await waitForReady();

      changeValue(nameInput(container), "Codex Relay");
      changeValue(byId(container, "codexApiKey"), "sk-codex");
      changeValue(
        byId(container, "codexBaseUrl"),
        "https://codex.example.com/v1",
      );
      changeValue(byId(container, "codexDefaultModel"), "gpt-test");
      await clickSubmit(user);

      const { payload, settings } = await getSubmittedPayload(onSubmit);
      expect(Object.keys(settings).sort()).toEqual(["auth", "config"]);
      expect(settings.auth).toEqual({ OPENAI_API_KEY: "sk-codex" });
      expect(parseToml(settings.config)).toEqual({
        model_provider: "custom",
        model: "gpt-test",
        model_reasoning_effort: "high",
        disable_response_storage: true,
        model_providers: {
          custom: {
            name: "custom",
            base_url: "https://codex.example.com/v1",
            wire_api: "responses",
            requires_openai_auth: true,
          },
        },
      });
      expect(payload.meta).toEqual({
        commonConfigEnabled: true,
        endpointAutoSelect: true,
        apiFormat: "openai_responses",
      });
    });

    it.each(["{ not json", "[1]", "null"])(
      "auth %j: blocks the save instead of persisting the stale default",
      async (auth) => {
        const { container, user, onSubmit, waitForReady } = renderProviderForm({
          appId: "codex",
        });
        await waitForReady();

        changeValue(nameInput(container), "Broken Codex");
        changeValue(
          byId(container, "codexBaseUrl"),
          "https://codex.example.com/v1",
        );
        changeValue(
          screen.getByPlaceholderText("codexConfig.authJsonPlaceholder"),
          auth,
        );
        await clickSubmit(user);

        expect(toast.error).toHaveBeenCalledWith(
          "providerForm.codexAuthInvalid",
        );
        expect(onSubmit).not.toHaveBeenCalled();
        // Hard reject: the soft-issue dialog (empty API key) is not shown.
        expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      },
    );

    it("empty auth: saves auth {} together with the edited TOML", async () => {
      const { container, user, onSubmit, waitForReady } = renderProviderForm({
        appId: "codex",
      });
      await waitForReady();

      changeValue(nameInput(container), "Keyless Codex");
      changeValue(
        byId(container, "codexBaseUrl"),
        "https://codex.example.com/v1",
      );
      changeValue(
        screen.getByPlaceholderText("codexConfig.authJsonPlaceholder"),
        "",
      );
      await clickSubmit(user);
      // Empty API key -> soft issue.
      await confirmSoftIssues(user);

      const { settings } = await getSubmittedPayload(onSubmit);
      expect(settings.auth).toEqual({});
      expect(
        (parseToml(settings.config) as Record<string, any>).model_providers
          .custom.base_url,
      ).toBe("https://codex.example.com/v1");
      expect(toast.error).not.toHaveBeenCalled();
    });
  });

  describe("gemini", () => {
    it("custom: writes the key and base URL into env", async () => {
      const { container, user, onSubmit, waitForReady } = renderProviderForm({
        appId: "gemini",
      });
      await waitForReady();

      changeValue(nameInput(container), "Gemini Relay");
      changeValue(byId(container, "apiKey"), "gm-key");
      changeValue(byId(container, "baseUrl"), "https://gemini.example.com/");
      await clickSubmit(user);

      const { payload, settings } = await getSubmittedPayload(onSubmit);
      expect(settings).toEqual({
        env: {
          GEMINI_API_KEY: "gm-key",
          GOOGLE_GEMINI_BASE_URL: "https://gemini.example.com",
        },
        config: {},
      });
      expect(payload.meta).toEqual({
        commonConfigEnabled: false,
        endpointAutoSelect: true,
      });
    });

    it.each(["{ not json", "[1]"])(
      "config %j: blocks the save",
      async (config) => {
        const { container, user, onSubmit, waitForReady } = renderProviderForm({
          appId: "gemini",
        });
        await waitForReady();

        changeValue(nameInput(container), "Broken Gemini");
        changeValue(byId(container, "apiKey"), "gm-key");
        changeValue(byId(container, "baseUrl"), "https://gemini.example.com");
        changeValue(screen.getByPlaceholderText(/"timeout": 30000/), config);
        await clickSubmit(user);

        expect(toast.error).toHaveBeenCalledWith(
          "providerForm.geminiConfigInvalid",
        );
        expect(onSubmit).not.toHaveBeenCalled();
      },
    );

    it("Google Official preset: persists its partnerPromotionKey", async () => {
      const { user, onSubmit, waitForReady } = renderProviderForm({
        appId: "gemini",
      });
      await waitForReady();

      await user.click(screen.getByRole("button", { name: /Google Official/ }));
      await clickSubmit(user);

      const { payload, settings } = await getSubmittedPayload(onSubmit);
      expect(payload).toMatchObject({
        name: "Google Official",
        presetId: "gemini-0",
        presetCategory: "official",
      });
      expect(payload.isPartner).toBeUndefined();
      expect(settings).toEqual({ env: {}, config: {} });
      // The backend detects Google OAuth by meta.partnerPromotionKey, so it
      // must survive even though the preset is not a partner.
      expect(payload.meta).toEqual({
        partnerPromotionKey: "google-official",
        commonConfigEnabled: false,
        endpointAutoSelect: true,
      });
    });
  });

  describe("additive apps", () => {
    it("opencode: submits the typed provider key", async () => {
      const { container, user, onSubmit, waitForReady } = renderProviderForm({
        appId: "opencode",
      });
      await waitForReady();

      changeValue(byId(container, "opencode-key"), "my-relay");
      changeValue(nameInput(container), "My Relay");
      changeValue(byId(container, "apiKey"), "sk-oc");
      changeValue(
        byId(container, "opencode-baseurl"),
        "https://oc.example.com/v1/",
      );
      await clickSubmit(user);
      // No models configured -> soft issue.
      await confirmSoftIssues(user);

      const { payload, settings } = await getSubmittedPayload(onSubmit);
      expect(payload.providerKey).toBe("my-relay");
      expect(settings).toEqual({
        npm: "@ai-sdk/openai-compatible",
        options: {
          baseURL: "https://oc.example.com/v1",
          apiKey: "sk-oc",
          setCacheKey: true,
        },
        models: {},
      });
      expect(payload.meta).toEqual({ endpointAutoSelect: true });
    });

    it("openclaw: submits the typed provider key", async () => {
      const { container, user, onSubmit, waitForReady } = renderProviderForm({
        appId: "openclaw",
      });
      await waitForReady();

      changeValue(byId(container, "openclaw-key"), "claw-relay");
      changeValue(nameInput(container), "Claw Relay");
      changeValue(byId(container, "apiKey"), "sk-claw");
      changeValue(
        byId(container, "openclaw-baseurl"),
        "https://claw.example.com/v1",
      );
      await clickSubmit(user);

      const { payload, settings } = await getSubmittedPayload(onSubmit);
      expect(payload.providerKey).toBe("claw-relay");
      expect(settings).toEqual({
        baseUrl: "https://claw.example.com/v1",
        apiKey: "sk-claw",
        api: "openai-completions",
        models: [],
      });
      expect(payload.meta).toEqual({ endpointAutoSelect: true });
    });

    it("hermes: submits the typed provider key", async () => {
      const { container, user, onSubmit, waitForReady } = renderProviderForm({
        appId: "hermes",
      });
      await waitForReady();

      changeValue(byId(container, "hermes-key"), "hermes-relay");
      changeValue(nameInput(container), "Hermes Relay");
      changeValue(byId(container, "apiKey"), "sk-hermes");
      changeValue(
        byId(container, "hermes-baseurl"),
        "https://hermes.example.com/v1",
      );
      await clickSubmit(user);

      const { payload, settings } = await getSubmittedPayload(onSubmit);
      expect(payload.providerKey).toBe("hermes-relay");
      expect(settings).toMatchObject({
        base_url: "https://hermes.example.com/v1",
        api_key: "sk-hermes",
      });
      expect(payload.meta).toEqual({ endpointAutoSelect: true });
    });

    it.each([
      { appId: "openclaw", errorKey: "openclaw.providerKeyDuplicate" },
      { appId: "hermes", errorKey: "hermes.form.providerKeyDuplicate" },
    ] as const)(
      "$appId: rejects a provider key that already exists in the live config",
      async ({ appId, errorKey }) => {
        setLiveProviderIds(appId, ["taken-key"]);
        const { container, user, onSubmit, waitForReady } = renderProviderForm({
          appId,
        });
        await waitForReady();

        changeValue(byId(container, `${appId}-key`), "taken-key");
        changeValue(nameInput(container), "Duplicate");
        changeValue(byId(container, "apiKey"), "sk-dup");
        changeValue(
          byId(container, `${appId}-baseurl`),
          "https://dup.example.com",
        );
        await clickSubmit(user);

        expect(toast.error).toHaveBeenCalledWith(errorKey);
        expect(onSubmit).not.toHaveBeenCalled();
        expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      },
    );
  });
});
