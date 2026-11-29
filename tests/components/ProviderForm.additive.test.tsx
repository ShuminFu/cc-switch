import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AppId } from "@/lib/api";
import type { Provider } from "@/types";
import { setLiveProviderIds, setProviders } from "../msw/state";
import { useRealZhLocale } from "../utils/realLocale";
import {
  clickSave,
  renderProviderForm,
  submitAndGetPayload,
} from "./providerFormTestUtils";

const toastErrorMock = vi.hoisted(() => vi.fn());
vi.mock("sonner", () => ({
  toast: {
    error: (...args: unknown[]) => toastErrorMock(...args),
    success: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

useRealZhLocale();

type AdditiveApp = "opencode" | "openclaw" | "hermes";

const keyInputId: Record<AdditiveApp, string> = {
  opencode: "opencode-key",
  openclaw: "openclaw-key",
  hermes: "hermes-key",
};

const editSettings: Record<AdditiveApp, Record<string, unknown>> = {
  opencode: {
    npm: "@ai-sdk/openai-compatible",
    options: { baseURL: "https://relay.example.com/v1", apiKey: "sk-old" },
    models: { "gpt-5": { name: "GPT 5" } },
  },
  openclaw: {
    baseUrl: "https://relay.example.com/v1",
    apiKey: "sk-old",
    api: "openai-completions",
    models: [{ id: "gpt-5", name: "GPT 5" }],
  },
  hermes: {
    name: "relay",
    base_url: "https://relay.example.com/v1",
    api_key: "sk-old",
    models: [{ id: "gpt-5" }],
  },
};

const apiKeyPath: Record<AdditiveApp, (s: any) => unknown> = {
  opencode: (s) => s.options.apiKey,
  openclaw: (s) => s.apiKey,
  hermes: (s) => s.api_key,
};

const duplicateMessage: Record<AdditiveApp, string> = {
  opencode: "此标识已被使用，请更换",
  openclaw: "此标识已被使用，请更换",
  hermes: "该供应商标识已存在",
};

function keyInput(appId: AdditiveApp) {
  return document.getElementById(keyInputId[appId]) as HTMLInputElement;
}

function existingProvider(id: string): Provider {
  return { id, name: id, settingsConfig: {} } as Provider;
}

beforeEach(() => {
  toastErrorMock.mockReset();
});

describe.each<AdditiveApp>(["opencode", "openclaw", "hermes"])(
  "ProviderForm (%s) provider key",
  (appId) => {
    it("submits the provider key and the edited settings", async () => {
      const { onSubmit } = renderProviderForm(
        appId,
        {
          name: "Relay",
          category: "custom",
          settingsConfig: editSettings[appId],
          meta: { costMultiplier: "2" },
        },
        { providerId: "my-relay" },
      );

      await waitFor(() => expect(keyInput(appId).value).toBe("my-relay"));
      const apiKeyInput = await screen.findByDisplayValue("sk-old");
      fireEvent.change(apiKeyInput, { target: { value: "sk-new" } });

      const values = await submitAndGetPayload(onSubmit);
      expect(values.providerKey).toBe("my-relay");
      const settings = JSON.parse(values.settingsConfig);
      expect(apiKeyPath[appId](settings)).toBe("sk-new");
      expect(values.meta?.costMultiplier).toBe("2");
      expect(values.meta?.commonConfigEnabled).toBeUndefined();
      expect(values.meta?.apiFormat).toBeUndefined();
      expect(values.meta?.endpointAutoSelect).toBe(true);
    });

    it("rejects an empty provider key", async () => {
      const { onSubmit } = renderProviderForm(appId);
      await screen.findByRole("button", { name: "保存" });

      clickSave();

      await waitFor(() => expect(toastErrorMock).toHaveBeenCalledTimes(1));
      expect(String(toastErrorMock.mock.calls[0][0])).toMatch(/标识/);
      expect(onSubmit).not.toHaveBeenCalled();
    });

    it("rejects a provider key that is already used", async () => {
      setProviders(appId as AppId, { taken: existingProvider("taken") });
      setLiveProviderIds(appId, ["live-one"]);
      const { onSubmit } = renderProviderForm(appId);
      await screen.findByRole("button", { name: "保存" });

      for (const key of ["live-one", "taken"]) {
        toastErrorMock.mockReset();
        fireEvent.change(keyInput(appId), { target: { value: key } });
        await waitFor(() =>
          expect(screen.getByText(duplicateMessage[appId])).toBeInTheDocument(),
        );
        clickSave();
        await waitFor(() =>
          expect(toastErrorMock).toHaveBeenCalledWith(duplicateMessage[appId]),
        );
      }
      expect(onSubmit).not.toHaveBeenCalled();
    });

    it("locks the key of a provider that is live in the app config", async () => {
      setLiveProviderIds(appId, ["my-relay"]);
      renderProviderForm(
        appId,
        { name: "Relay", settingsConfig: editSettings[appId] },
        { providerId: "my-relay" },
      );

      await waitFor(() => expect(keyInput(appId)).toBeDisabled());
    });

    it("sanitizes typed keys to lowercase letters, digits and dashes", async () => {
      renderProviderForm(appId);
      await screen.findByRole("button", { name: "保存" });

      fireEvent.change(keyInput(appId), { target: { value: "My_Key 1" } });
      expect(keyInput(appId).value).toBe("mykey1");
    });
  },
);

describe("ProviderForm (OpenCode)", () => {
  it("asks for confirmation when no model is configured", async () => {
    const { onSubmit } = renderProviderForm("opencode");
    await screen.findByRole("button", { name: "保存" });

    fireEvent.change(keyInput("opencode"), { target: { value: "relay" } });
    fireEvent.change(screen.getByLabelText("供应商名称"), {
      target: { value: "Relay" },
    });
    clickSave();

    expect(
      await screen.findByText(/请至少添加一个模型配置/),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "仍要保存" }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit.mock.calls[0][0].providerKey).toBe("relay");
  });

  it("submits the OMO agents / other fields draft", async () => {
    const { onSubmit } = renderProviderForm(
      "opencode",
      {
        name: "OMO",
        category: "omo",
        settingsConfig: {
          agents: { sisyphus: { model: "relay/gpt-5" } },
          otherFields: { experimental: true },
        },
      },
      { providerId: "omo-1234" },
    );

    await screen.findByRole("button", { name: "保存" });
    expect(document.getElementById("opencode-key")).toBeNull();

    const values = await submitAndGetPayload(onSubmit);
    expect(JSON.parse(values.settingsConfig)).toEqual({
      agents: { sisyphus: { model: "relay/gpt-5" } },
      otherFields: { experimental: true },
    });
    expect(values.providerKey).toBeUndefined();
    expect(values.presetCategory).toBe("omo");
  });
});

describe("ProviderForm (OpenClaw)", () => {
  it("rebases a preset's suggested defaults onto the submitted key", async () => {
    const { onSubmit } = renderProviderForm("openclaw");

    fireEvent.click(await screen.findByRole("button", { name: /胜算云/ }));
    await waitFor(() =>
      expect(screen.getByDisplayValue("胜算云")).toBeInTheDocument(),
    );
    fireEvent.change(keyInput("openclaw"), { target: { value: "my-ssy" } });

    clickSave();
    // The preset has no API key yet: accept the soft-validation prompt if any.
    const saveAnyway = await screen
      .findByRole("button", { name: "仍要保存" }, { timeout: 300 })
      .catch(() => null);
    if (saveAnyway) fireEvent.click(saveAnyway);

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    const values = onSubmit.mock.calls[0][0];
    expect(values.providerKey).toBe("my-ssy");
    expect(values.presetId).toBe("openclaw-0");
    expect(values.presetCategory).toBe("aggregator");
    expect(values.suggestedDefaults?.model).toEqual({
      primary: "my-ssy/anthropic/claude-opus-4.8",
      fallbacks: ["my-ssy/anthropic/claude-sonnet-5"],
    });
    expect(Object.keys(values.suggestedDefaults?.modelCatalog ?? {})).toEqual([
      "my-ssy/anthropic/claude-opus-4.8",
      "my-ssy/anthropic/claude-sonnet-5",
    ]);
    expect(JSON.parse(values.settingsConfig).api).toBe("anthropic-messages");
  });
});
