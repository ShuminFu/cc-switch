import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClientProvider, type QueryClient } from "@tanstack/react-query";
import type { PropsWithChildren } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useHermesFormState } from "@/components/providers/forms/hooks/useHermesFormState";
import type { AppId } from "@/lib/api";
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
const renderHermesFormState = (
  initialSettingsConfig: Record<string, unknown>,
  appId: AppId = "hermes",
) => {
  let settingsConfig = JSON.stringify(initialSettingsConfig, null, 2);
  const onSettingsConfigChange = vi.fn((nextConfig: string) => {
    settingsConfig = nextConfig;
  });

  const hook = renderHook(
    (props: { settingsConfig: string }) =>
      useHermesFormState({
        appId,
        providerId: "hermes-relay",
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

const base = {
  name: "hermes-relay",
  base_url: "https://old.example.com/v1",
  api_key: "sk-old",
  models: [{ id: "model-a" }],
};

describe("useHermesFormState settingsConfig sync", () => {
  it("re-syncs fields from an external JSON edit", () => {
    const { result, editJson } = renderHermesFormState(base);
    expect(result.current.hermesApiMode).toBe("chat_completions");
    expect(result.current.hermesRateLimitDelay).toBeUndefined();

    editJson({
      ...base,
      base_url: "https://json.example.com/v1",
      api_key: "sk-json",
      api_mode: "anthropic_messages",
      models: [{ id: "model-b", context_length: 128000 }],
      rate_limit_delay: 2,
    });

    expect(result.current.hermesBaseUrl).toBe("https://json.example.com/v1");
    expect(result.current.hermesApiKey).toBe("sk-json");
    expect(result.current.hermesApiMode).toBe("anthropic_messages");
    expect(result.current.hermesModels).toEqual([
      { id: "model-b", context_length: 128000 },
    ]);
    expect(result.current.hermesRateLimitDelay).toBe(2);
  });

  it("keeps a model added in the JSON when another model is renamed", () => {
    const { result, editJson, getSettings, syncForm } =
      renderHermesFormState(base);

    editJson({ ...base, models: [...base.models, { id: "json-model" }] });

    act(() => {
      result.current.handleHermesModelsChange(
        result.current.hermesModels.map((m) =>
          m.id === "model-a" ? { ...m, id: "model-a2" } : m,
        ),
      );
    });
    syncForm();

    expect(getSettings().models).toEqual([
      { id: "model-a2" },
      { id: "json-model" },
    ]);
  });

  it("does not re-parse its own writes", () => {
    const { result, onSettingsConfigChange, getSettings, syncForm } =
      renderHermesFormState(base);

    act(() => {
      result.current.handleHermesBaseUrlChange("https://typed.example.com/");
    });
    syncForm();

    expect(onSettingsConfigChange).toHaveBeenCalledTimes(1);
    expect(getSettings().base_url).toBe("https://typed.example.com");
    expect(result.current.hermesBaseUrl).toBe("https://typed.example.com/");
  });

  it("keeps the provider key on external edits", () => {
    const { result, editJson } = renderHermesFormState(base);

    act(() => {
      result.current.setHermesProviderKey("typed-key");
    });
    editJson({ ...base, api_key: "sk-json" });

    expect(result.current.hermesApiKey).toBe("sk-json");
    expect(result.current.hermesProviderKey).toBe("typed-key");
  });

  it.each(["{ not json", "[1, 2]", "null"])(
    "ignores %s from the JSON editor",
    (raw) => {
      const { result, editJson } = renderHermesFormState(base);

      expect(() => editJson(raw)).not.toThrow();

      expect(result.current.hermesBaseUrl).toBe(base.base_url);
      expect(result.current.hermesModels).toEqual(base.models);
    },
  );

  it("leaves out model entries the editors cannot render", () => {
    const { result, editJson } = renderHermesFormState(base);

    expect(() =>
      editJson({ ...base, models: [null, 7, "x", [], { id: "model-b" }] }),
    ).not.toThrow();

    expect(result.current.hermesModels).toEqual([{ id: "model-b" }]);
  });

  it("leaves out unusable model entries of a saved config on load", () => {
    const { result } = renderHermesFormState({
      ...base,
      models: [null, { id: "saved" }],
    });

    expect(result.current.hermesModels).toEqual([{ id: "saved" }]);
  });

  it("does not parse settingsConfig for other apps", () => {
    const parse = vi.spyOn(JSON, "parse");
    const marker = JSON.stringify({ base_url: "https://marker.example.com" });
    const { result, editJson } = renderHermesFormState({}, "claude");

    editJson(marker);

    expect(parse.mock.calls.some(([arg]) => arg === marker)).toBe(false);
    expect(result.current.hermesBaseUrl).toBe("");
    parse.mockRestore();
  });
});
