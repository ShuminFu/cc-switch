import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClientProvider, type QueryClient } from "@tanstack/react-query";
import type { PropsWithChildren } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  OPENCLAW_DEFAULT_USER_AGENT,
  useOpenclawFormState,
} from "@/components/providers/forms/hooks/useOpenclawFormState";
import type { AppId } from "@/lib/api";
import type { OpenClawModel } from "@/types";
import { createTestQueryClient } from "../utils/testQueryClient";

const queryClients: QueryClient[] = [];

// The hook loads the app's providers (served by the global MSW handlers); let
// that request finish so it does not outlive the mock server.
afterEach(async () => {
  await waitFor(() =>
    expect(queryClients.every((client) => client.isFetching() === 0)).toBe(
      true,
    ),
  );
  queryClients.length = 0;
});

const createWrapper = () => {
  const client = createTestQueryClient();
  queryClients.push(client);
  return ({ children }: PropsWithChildren) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
};

/**
 * Mirrors ProviderForm: the hook writes through onSettingsConfigChange, and
 * the form re-renders it with the watched settingsConfig string.
 */
const renderOpenclawFormState = (
  initialSettingsConfig: Record<string, unknown>,
  appId: AppId = "openclaw",
) => {
  let settingsConfig = JSON.stringify(initialSettingsConfig, null, 2);
  const onSettingsConfigChange = vi.fn((nextConfig: string) => {
    settingsConfig = nextConfig;
  });

  const hook = renderHook(
    (props: { settingsConfig: string }) =>
      useOpenclawFormState({
        appId,
        providerId: "claw",
        initialData: { settingsConfig: initialSettingsConfig },
        onSettingsConfigChange,
        getSettingsConfig: () => settingsConfig,
        settingsConfig: props.settingsConfig,
      }),
    { initialProps: { settingsConfig }, wrapper: createWrapper() },
  );

  const syncForm = () => hook.rerender({ settingsConfig });
  const editJson = (next: Record<string, unknown> | string) => {
    settingsConfig =
      typeof next === "string" ? next : JSON.stringify(next, null, 2);
    hook.rerender({ settingsConfig });
  };

  return {
    ...hook,
    onSettingsConfigChange,
    getSettings: () => JSON.parse(settingsConfig) as Record<string, any>,
    syncForm,
    editJson,
  };
};

const model = (id: string): OpenClawModel => ({ id, name: id.toUpperCase() });

const base = {
  baseUrl: "https://old.example.com/v1",
  apiKey: "sk-old",
  api: "openai-completions",
  models: [model("model-a")],
};

describe("useOpenclawFormState", () => {
  describe("settingsConfig sync", () => {
    it("re-syncs fields from an external JSON edit", () => {
      const { result, editJson } = renderOpenclawFormState(base);
      expect(result.current.openclawUserAgent).toBe(false);

      editJson({
        baseUrl: "https://json.example.com/v1",
        apiKey: "sk-json",
        api: "anthropic-messages",
        models: [model("model-b")],
        headers: { "user-agent": "Custom/1.0" },
      });

      expect(result.current.openclawBaseUrl).toBe(
        "https://json.example.com/v1",
      );
      expect(result.current.openclawApiKey).toBe("sk-json");
      expect(result.current.openclawApi).toBe("anthropic-messages");
      expect(result.current.openclawModels).toEqual([model("model-b")]);
      expect(result.current.openclawUserAgent).toBe(true);
    });

    it("keeps a model added in the JSON when another model is renamed", () => {
      const { result, editJson, getSettings, syncForm } =
        renderOpenclawFormState(base);

      editJson({ ...base, models: [...base.models, model("json-model")] });

      act(() => {
        result.current.handleOpenclawModelsChange(
          result.current.openclawModels.map((m) =>
            m.id === "model-a" ? { ...m, id: "model-a2" } : m,
          ),
        );
      });
      syncForm();

      expect(getSettings().models).toEqual([
        { ...model("model-a"), id: "model-a2" },
        model("json-model"),
      ]);
    });

    it("does not re-parse its own writes", () => {
      const { result, onSettingsConfigChange, getSettings, syncForm } =
        renderOpenclawFormState(base);

      act(() => {
        result.current.handleOpenclawBaseUrlChange(
          "https://typed.example.com/",
        );
      });
      syncForm();

      expect(onSettingsConfigChange).toHaveBeenCalledTimes(1);
      expect(getSettings().baseUrl).toBe("https://typed.example.com");
      expect(result.current.openclawBaseUrl).toBe("https://typed.example.com/");
    });

    it.each(["{ not json", "[1, 2]", "null"])(
      "ignores %s from the JSON editor",
      (raw) => {
        const { result, editJson } = renderOpenclawFormState(base);

        expect(() => editJson(raw)).not.toThrow();

        expect(result.current.openclawBaseUrl).toBe(base.baseUrl);
        expect(result.current.openclawModels).toEqual(base.models);
      },
    );

    it("ignores wrongly typed fields instead of passing them to the editors", () => {
      const { result, editJson } = renderOpenclawFormState(base);

      editJson({ baseUrl: 42, models: { not: "an array" } });

      expect(result.current.openclawBaseUrl).toBe("");
      expect(result.current.openclawModels).toEqual([]);
    });

    it("leaves out model entries the editors cannot render", () => {
      const { result, editJson } = renderOpenclawFormState(base);

      expect(() =>
        editJson({ ...base, models: [null, 7, "x", [], model("model-b")] }),
      ).not.toThrow();

      expect(result.current.openclawModels).toEqual([model("model-b")]);
    });

    it("drops a model input that is not an array", () => {
      const { result, editJson } = renderOpenclawFormState(base);

      editJson({
        ...base,
        models: [
          { ...model("half-typed"), input: {} },
          { ...model("with-input"), input: ["text", "image"] },
        ],
      });

      expect(result.current.openclawModels).toEqual([
        model("half-typed"),
        { ...model("with-input"), input: ["text", "image"] },
      ]);
    });

    it("leaves out unusable model entries of a saved config on load", () => {
      const { result } = renderOpenclawFormState({
        ...base,
        models: [null, { ...model("saved"), input: "text" }],
      });

      expect(result.current.openclawModels).toEqual([model("saved")]);
    });

    it("does not parse settingsConfig for other apps", () => {
      const parse = vi.spyOn(JSON, "parse");
      const marker = JSON.stringify({ baseUrl: "https://marker.example.com" });
      const { result, editJson } = renderOpenclawFormState({}, "claude");

      editJson(marker);

      expect(parse.mock.calls.some(([arg]) => arg === marker)).toBe(false);
      expect(result.current.openclawBaseUrl).toBe("");
      parse.mockRestore();
    });
  });

  describe("User-Agent toggle", () => {
    it.each([
      {
        name: "enabling adds the default UA next to other headers",
        headers: { "X-Foo": "1" },
        enabled: true,
        expected: { "X-Foo": "1", "User-Agent": OPENCLAW_DEFAULT_USER_AGENT },
      },
      {
        name: "enabling without headers creates them",
        headers: undefined,
        enabled: true,
        expected: { "User-Agent": OPENCLAW_DEFAULT_USER_AGENT },
      },
      {
        name: "enabling keeps an existing custom UA value",
        headers: { "User-Agent": "Custom/1.0", "X-Foo": "1" },
        enabled: true,
        expected: { "User-Agent": "Custom/1.0", "X-Foo": "1" },
      },
      {
        name: "enabling reuses a lower-case user-agent header",
        headers: { "user-agent": "Custom/1.0" },
        enabled: true,
        expected: { "user-agent": "Custom/1.0" },
      },
      {
        name: "disabling removes only the UA",
        headers: { "X-Foo": "1", "User-Agent": OPENCLAW_DEFAULT_USER_AGENT },
        enabled: false,
        expected: { "X-Foo": "1" },
      },
      {
        name: "disabling removes a lower-case user-agent header",
        headers: { "user-agent": "Custom/1.0", Authorization: "Bearer x" },
        enabled: false,
        expected: { Authorization: "Bearer x" },
      },
      {
        name: "disabling the only header removes the headers key",
        headers: { "User-Agent": OPENCLAW_DEFAULT_USER_AGENT },
        enabled: false,
        expected: undefined,
      },
    ])("$name", ({ headers, enabled, expected }) => {
      const initial = headers ? { ...base, headers } : base;
      const { result, getSettings } = renderOpenclawFormState(initial);

      act(() => {
        result.current.handleOpenclawUserAgentChange(enabled);
      });

      const settings = getSettings();
      if (expected === undefined) {
        expect(settings).not.toHaveProperty("headers");
      } else {
        expect(settings.headers).toEqual(expected);
      }
      expect(result.current.openclawUserAgent).toBe(enabled);
      expect(settings.models).toEqual(base.models);
    });

    it("detects a lower-case user-agent header on load", () => {
      const { result } = renderOpenclawFormState({
        ...base,
        headers: { "user-agent": "Custom/1.0" },
      });

      expect(result.current.openclawUserAgent).toBe(true);
    });
  });
});
