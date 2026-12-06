import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Provider } from "@/types";

const apiMocks = vi.hoisted(() => ({
  getCurrent: vi.fn(),
  getLiveProviderSettings: vi.fn(),
  getOpenClawLiveProvider: vi.fn(),
}));

const formSubmitExtras = vi.hoisted(() => ({
  value: {} as Record<string, unknown>,
}));

const formRenderSpy = vi.hoisted(() => vi.fn());

vi.mock("@/lib/api", () => ({
  providersApi: {
    getCurrent: apiMocks.getCurrent,
  },
  vscodeApi: {
    getLiveProviderSettings: apiMocks.getLiveProviderSettings,
  },
  openclawApi: {
    getLiveProvider: apiMocks.getOpenClawLiveProvider,
  },
}));

vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({
    isOpen,
    children,
    footer,
  }: {
    isOpen: boolean;
    children: React.ReactNode;
    footer?: React.ReactNode;
  }) =>
    isOpen ? (
      <div>
        <div>{children}</div>
        <div>{footer}</div>
      </div>
    ) : null,
}));

vi.mock("@/components/providers/forms/ProviderForm", () => ({
  ProviderForm: ({
    initialData,
    onSubmit,
    isProxyTakeover,
  }: {
    initialData: {
      name?: string;
      websiteUrl?: string;
      notes?: string;
      settingsConfig?: Record<string, unknown>;
      meta?: Record<string, unknown>;
      icon?: string;
      iconColor?: string;
    };
    onSubmit: (values: {
      name: string;
      websiteUrl: string;
      notes?: string;
      settingsConfig: string;
      meta?: Record<string, unknown>;
      icon?: string;
      iconColor?: string;
    }) => void;
    isProxyTakeover?: boolean;
  }) => {
    formRenderSpy(initialData);
    return (
      <form
        id="provider-form"
        onSubmit={(event) => {
          event.preventDefault();
          onSubmit({
            name: initialData.name ?? "",
            websiteUrl: initialData.websiteUrl ?? "",
            notes: initialData.notes,
            settingsConfig: JSON.stringify(initialData.settingsConfig ?? {}),
            meta: initialData.meta,
            icon: initialData.icon,
            iconColor: initialData.iconColor,
            ...formSubmitExtras.value,
          });
        }}
      >
        <output data-testid="settings-config">
          {JSON.stringify(initialData.settingsConfig ?? {})}
        </output>
        <output data-testid="is-proxy-takeover">
          {isProxyTakeover ? "true" : "false"}
        </output>
      </form>
    );
  },
}));

import { EditProviderDialog } from "@/components/providers/EditProviderDialog";

describe("EditProviderDialog", () => {
  beforeEach(() => {
    apiMocks.getCurrent.mockReset();
    apiMocks.getLiveProviderSettings.mockReset();
    apiMocks.getOpenClawLiveProvider.mockReset();
    formSubmitExtras.value = {};
    formRenderSpy.mockReset();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("保留 Codex 数据库中的 modelCatalog，避免 live 配置缺字段时清空模型映射", async () => {
    const dbModelCatalog = {
      models: [
        {
          model: "deepseek-v4-flash",
          displayName: "DeepSeek V4 Flash",
          contextWindow: 1000000,
        },
      ],
    };
    const provider: Provider = {
      id: "deepseek",
      name: "DeepSeek",
      category: "aggregator",
      settingsConfig: {
        auth: {
          OPENAI_API_KEY: "db-key",
        },
        config: 'model_provider = "custom"\nmodel = "deepseek-v4-flash"\n',
        modelCatalog: dbModelCatalog,
      },
    };
    const liveSettings = {
      auth: {
        OPENAI_API_KEY: "live-key",
      },
      config: 'model_provider = "custom"\nmodel = "deepseek-v4-pro"\n',
    };
    const handleSubmit = vi.fn().mockResolvedValue(undefined);

    apiMocks.getCurrent.mockResolvedValue(provider.id);
    apiMocks.getLiveProviderSettings.mockResolvedValue(liveSettings);

    render(
      <EditProviderDialog
        open
        provider={provider}
        onOpenChange={vi.fn()}
        onSubmit={handleSubmit}
        appId="codex"
      />,
    );

    await waitFor(() => {
      expect(
        JSON.parse(screen.getByTestId("settings-config").textContent ?? "{}"),
      ).toEqual({
        ...liveSettings,
        modelCatalog: dbModelCatalog,
      });
    });

    fireEvent.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));
    expect(handleSubmit.mock.calls[0][0].provider.settingsConfig).toEqual({
      ...liveSettings,
      modelCatalog: dbModelCatalog,
    });
  });

  it("代理接管中编辑 Codex 供应商时展示数据库配置而不是读取 live 代理配置", async () => {
    const provider: Provider = {
      id: "deepseek",
      name: "DeepSeek",
      category: "custom",
      settingsConfig: {
        auth: {
          OPENAI_API_KEY: "db-key",
        },
        config:
          'model_provider = "custom"\n[model_providers.custom]\nbase_url = "https://api.deepseek.com/v1"\n',
      },
    };

    apiMocks.getCurrent.mockResolvedValue(provider.id);
    apiMocks.getLiveProviderSettings.mockResolvedValue({
      auth: {
        OPENAI_API_KEY: "PROXY_MANAGED",
      },
      config:
        'model_provider = "custom"\n[model_providers.custom]\nbase_url = "http://127.0.0.1:15721/v1"\nexperimental_bearer_token = "PROXY_MANAGED"\n',
    });

    render(
      <EditProviderDialog
        open
        provider={provider}
        onOpenChange={vi.fn()}
        onSubmit={vi.fn()}
        appId="codex"
        isProxyTakeover
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("is-proxy-takeover").textContent).toBe("true");
    });

    expect(apiMocks.getLiveProviderSettings).not.toHaveBeenCalled();
    expect(
      JSON.parse(screen.getByTestId("settings-config").textContent ?? "{}"),
    ).toEqual(provider.settingsConfig);
  });
  describe("provider key renames", () => {
    const renderAndSubmit = async (
      appId: "hermes" | "openclaw" | "claude",
      provider: Provider,
    ) => {
      const handleSubmit = vi.fn().mockResolvedValue(undefined);
      render(
        <EditProviderDialog
          open
          provider={provider}
          onOpenChange={vi.fn()}
          onSubmit={handleSubmit}
          appId={appId}
        />,
      );
      fireEvent.click(
        await screen.findByRole("button", { name: "common.save" }),
      );
      await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));
      return handleSubmit.mock.calls[0][0] as {
        provider: Provider;
        originalId?: string;
      };
    };

    it("applies a changed Hermes provider key and forwards the original id", async () => {
      const provider: Provider = {
        id: "old-key",
        name: "Hermes Relay",
        settingsConfig: { base_url: "https://hermes.example.com" },
      };
      apiMocks.getCurrent.mockResolvedValue("");
      formSubmitExtras.value = { providerKey: "  new-key  " };

      const payload = await renderAndSubmit("hermes", provider);

      expect(payload.provider.id).toBe("new-key");
      expect(payload.originalId).toBe("old-key");
    });

    it("keeps the Hermes provider id when the key is unchanged", async () => {
      const provider: Provider = {
        id: "old-key",
        name: "Hermes Relay",
        settingsConfig: {},
      };
      apiMocks.getCurrent.mockResolvedValue("");
      formSubmitExtras.value = { providerKey: "old-key" };

      const payload = await renderAndSubmit("hermes", provider);

      expect(payload.provider.id).toBe("old-key");
      expect(payload.originalId).toBe("old-key");
    });

    it("still applies OpenClaw provider key renames", async () => {
      const provider: Provider = {
        id: "claw-old",
        name: "Claw",
        settingsConfig: { baseUrl: "https://claw.example.com" },
      };
      apiMocks.getOpenClawLiveProvider.mockResolvedValue(null);
      formSubmitExtras.value = { providerKey: "claw-new" };

      const payload = await renderAndSubmit("openclaw", provider);

      expect(payload.provider.id).toBe("claw-new");
      expect(payload.originalId).toBe("claw-old");
    });

    it("never changes the id of non-additive apps", async () => {
      const provider: Provider = {
        id: "claude-id",
        name: "Claude Relay",
        settingsConfig: { env: {} },
      };
      apiMocks.getCurrent.mockResolvedValue("");
      formSubmitExtras.value = { providerKey: "x" };

      const payload = await renderAndSubmit("claude", provider);

      expect(payload.provider.id).toBe("claude-id");
      expect(payload.originalId).toBe("claude-id");
    });
  });
  describe("live config loading", () => {
    const recordedSettingsConfigs = () =>
      formRenderSpy.mock.calls.map(
        ([initialData]) =>
          (initialData as { settingsConfig?: Record<string, unknown> })
            .settingsConfig,
      );

    it("falls back to the stored config when getCurrent rejects", async () => {
      const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
      const provider: Provider = {
        id: "relay",
        name: "Relay",
        settingsConfig: { env: { ANTHROPIC_BASE_URL: "https://db.example" } },
      };
      apiMocks.getCurrent.mockRejectedValue(new Error("ipc failed"));

      render(
        <EditProviderDialog
          open
          provider={provider}
          onOpenChange={vi.fn()}
          onSubmit={vi.fn()}
          appId="claude"
        />,
      );

      const output = await screen.findByTestId("settings-config");
      expect(JSON.parse(output.textContent ?? "{}")).toEqual(
        provider.settingsConfig,
      );
      expect(apiMocks.getLiveProviderSettings).not.toHaveBeenCalled();
      expect(warn).toHaveBeenCalled();
      expect(recordedSettingsConfigs().length).toBeGreaterThan(0);
      for (const config of recordedSettingsConfigs()) {
        expect(config).toEqual(provider.settingsConfig);
      }
      expect(
        screen.getByRole("button", { name: "common.save" }),
      ).not.toBeDisabled();
    });

    it("renders the form with the stored config when the live config is null", async () => {
      const provider: Provider = {
        id: "relay",
        name: "Relay",
        settingsConfig: { env: { ANTHROPIC_BASE_URL: "https://db.example" } },
      };
      apiMocks.getCurrent.mockResolvedValue(provider.id);
      apiMocks.getLiveProviderSettings.mockResolvedValue(null);

      render(
        <EditProviderDialog
          open
          provider={provider}
          onOpenChange={vi.fn()}
          onSubmit={vi.fn()}
          appId="claude"
        />,
      );

      const output = await screen.findByTestId("settings-config");
      expect(apiMocks.getLiveProviderSettings).toHaveBeenCalledWith("claude");
      expect(JSON.parse(output.textContent ?? "{}")).toEqual(
        provider.settingsConfig,
      );
    });

    it("mounts the OpenClaw form with the live config as its first initialData", async () => {
      const provider: Provider = {
        id: "claw",
        name: "Claw",
        settingsConfig: { baseUrl: "db", models: [{ id: "db-model" }] },
      };
      const live = { baseUrl: "live", models: [{ id: "live-model" }] };
      apiMocks.getOpenClawLiveProvider.mockResolvedValue(live);

      render(
        <EditProviderDialog
          open
          provider={provider}
          onOpenChange={vi.fn()}
          onSubmit={vi.fn()}
          appId="openclaw"
        />,
      );

      await screen.findByTestId("settings-config");
      expect(apiMocks.getOpenClawLiveProvider).toHaveBeenCalledWith("claw");
      const configs = recordedSettingsConfigs();
      expect(configs[0]?.baseUrl).toBe("live");
      expect(configs.every((config) => config?.baseUrl === "live")).toBe(true);
    });

    it("keeps the form unmounted and Save disabled until loading settles", async () => {
      const provider: Provider = {
        id: "relay",
        name: "Relay",
        settingsConfig: { env: {} },
      };
      let resolveCurrent: (value: string) => void = () => {};
      apiMocks.getCurrent.mockReturnValue(
        new Promise<string>((resolve) => {
          resolveCurrent = resolve;
        }),
      );

      render(
        <EditProviderDialog
          open
          provider={provider}
          onOpenChange={vi.fn()}
          onSubmit={vi.fn()}
          appId="claude"
        />,
      );

      await waitFor(() => expect(apiMocks.getCurrent).toHaveBeenCalled());
      expect(
        screen.getByRole("button", { name: "common.save" }),
      ).toBeDisabled();
      expect(screen.queryByTestId("settings-config")).toBeNull();
      expect(formRenderSpy).not.toHaveBeenCalled();

      resolveCurrent("another-provider");

      await screen.findByTestId("settings-config");
      expect(
        screen.getByRole("button", { name: "common.save" }),
      ).not.toBeDisabled();
      expect(apiMocks.getLiveProviderSettings).not.toHaveBeenCalled();
    });
  });
});
