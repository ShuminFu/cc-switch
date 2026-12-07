import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Provider } from "@/types";

// Lets a test choose the providerKey the mocked ProviderForm submits.
const formSubmitOverrides = vi.hoisted(() => ({
  providerKey: undefined as string | undefined,
}));

// settingsConfig of every render of the mocked ProviderForm, in order.
const formRenders = vi.hoisted(() => [] as unknown[]);

const apiMocks = vi.hoisted(() => ({
  getCurrent: vi.fn(),
  getLiveProviderSettings: vi.fn(),
  getOpenClawLiveProvider: vi.fn(),
}));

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

// When set, a closed panel keeps rendering its children, like the real panel
// does during its exit animation.
const panelMock = vi.hoisted(() => ({ renderWhileClosing: false }));

vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({
    isOpen,
    children,
    footer,
    isDirty,
    onSave,
    saveDisabled,
  }: {
    isOpen: boolean;
    children: React.ReactNode;
    footer?: React.ReactNode;
    isDirty?: boolean;
    onSave?: () => void;
    saveDisabled?: boolean;
  }) =>
    isOpen || panelMock.renderWhileClosing ? (
      <div>
        <div>{children}</div>
        <div>{footer}</div>
        <span data-testid="panel-dirty">{String(isDirty)}</span>
        <span data-testid="panel-save-disabled">{String(saveDisabled)}</span>
        <button type="button" onClick={() => onSave?.()}>
          panel-mod-s
        </button>
      </div>
    ) : null,
}));

vi.mock("@/components/providers/forms/ProviderForm", () => ({
  ProviderForm: ({
    initialData,
    onSubmit,
    onDirtyChange,
    onSubmittingChange,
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
      providerKey?: string;
    }) => void;
    onDirtyChange?: (dirty: boolean) => void;
    onSubmittingChange?: (submitting: boolean) => void;
    isProxyTakeover?: boolean;
  }) => {
    formRenders.push(initialData.settingsConfig);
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
            providerKey: formSubmitOverrides.providerKey,
          });
        }}
      >
        <output data-testid="settings-config">
          {JSON.stringify(initialData.settingsConfig ?? {})}
        </output>
        <output data-testid="is-proxy-takeover">
          {isProxyTakeover ? "true" : "false"}
        </output>
        <button type="button" onClick={() => onDirtyChange?.(true)}>
          mark-dirty
        </button>
        <button type="button" onClick={() => onDirtyChange?.(false)}>
          mark-clean
        </button>
        <button type="button" onClick={() => onSubmittingChange?.(true)}>
          mark-submitting
        </button>
      </form>
    );
  },
}));

import { EditProviderDialog } from "@/components/providers/EditProviderDialog";

describe("EditProviderDialog", () => {
  beforeEach(() => {
    formSubmitOverrides.providerKey = undefined;
    formRenders.length = 0;
    panelMock.renderWhileClosing = false;
    apiMocks.getCurrent.mockReset();
    apiMocks.getLiveProviderSettings.mockReset();
    apiMocks.getOpenClawLiveProvider.mockReset();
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
  const submitWithProviderKey = async (
    appId: "hermes" | "claude",
    providerKey: string,
  ) => {
    const provider: Provider = {
      id: "old-key",
      name: "Relay",
      category: "custom",
      settingsConfig:
        appId === "hermes"
          ? { name: "old-key", base_url: "https://relay.example.com/v1" }
          : { env: { ANTHROPIC_BASE_URL: "https://relay.example.com" } },
    };
    const handleSubmit = vi.fn().mockResolvedValue(undefined);
    apiMocks.getCurrent.mockResolvedValue("some-other-provider");
    formSubmitOverrides.providerKey = providerKey;

    render(
      <EditProviderDialog
        open
        provider={provider}
        onOpenChange={vi.fn()}
        onSubmit={handleSubmit}
        appId={appId}
      />,
    );

    // The form mounts once the live read has resolved
    await screen.findByTestId("settings-config");
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));
    return handleSubmit.mock.calls[0][0] as {
      provider: Provider;
      originalId?: string;
    };
  };

  it("hermes: uses providerKey as next id", async () => {
    const payload = await submitWithProviderKey("hermes", "  new-key  ");
    expect(payload.provider.id).toBe("new-key");
    expect(payload.originalId).toBe("old-key");
  });

  it("hermes: blank providerKey keeps id", async () => {
    const payload = await submitWithProviderKey("hermes", "   ");
    expect(payload.provider.id).toBe("old-key");
    expect(payload.originalId).toBe("old-key");
  });

  it("claude: ignores providerKey", async () => {
    const payload = await submitWithProviderKey("claude", "new-key");
    expect(payload.provider.id).toBe("old-key");
    expect(payload.originalId).toBe("old-key");
  });
  describe("live config gating", () => {
    const deferred = <T,>() => {
      let resolve!: (value: T) => void;
      const promise = new Promise<T>((res) => {
        resolve = res;
      });
      return { promise, resolve };
    };

    const settingsShown = () =>
      JSON.parse(screen.getByTestId("settings-config").textContent ?? "{}");

    it("does not render the form until openclaw live config resolves", async () => {
      const provider: Provider = {
        id: "relay",
        name: "Relay",
        settingsConfig: { baseUrl: "https://db.example.com/v1", models: [] },
      };
      const live = {
        baseUrl: "https://live.example.com/v1",
        models: [{ id: "live-model", name: "Live" }],
      };
      const pending = deferred<unknown>();
      apiMocks.getOpenClawLiveProvider.mockReturnValue(pending.promise);

      render(
        <EditProviderDialog
          open
          provider={provider}
          onOpenChange={vi.fn()}
          onSubmit={vi.fn()}
          appId="openclaw"
        />,
      );

      expect(
        screen.getByRole("status", { name: "common.loading" }),
      ).toBeInTheDocument();
      expect(screen.queryByTestId("settings-config")).not.toBeInTheDocument();
      expect(
        screen.getByRole("button", { name: "common.save" }),
      ).toBeDisabled();

      pending.resolve(live);

      await screen.findByTestId("settings-config");
      expect(
        screen.queryByRole("status", { name: "common.loading" }),
      ).not.toBeInTheDocument();
      expect(screen.getByRole("button", { name: "common.save" })).toBeEnabled();
      expect(formRenders[0]).toEqual(live);
      expect(settingsShown()).toEqual(live);
      expect(apiMocks.getOpenClawLiveProvider).toHaveBeenCalledWith("relay");
    });

    it("first initialData contains live settings for the current provider", async () => {
      const provider: Provider = {
        id: "relay",
        name: "Relay",
        settingsConfig: {
          env: { ANTHROPIC_BASE_URL: "https://db.example.com" },
        },
      };
      const live = {
        env: { ANTHROPIC_BASE_URL: "https://live.example.com" },
      };
      apiMocks.getCurrent.mockResolvedValue("relay");
      apiMocks.getLiveProviderSettings.mockResolvedValue(live);

      render(
        <EditProviderDialog
          open
          provider={provider}
          onOpenChange={vi.fn()}
          onSubmit={vi.fn()}
          appId="claude"
        />,
      );

      expect(
        screen.getByRole("status", { name: "common.loading" }),
      ).toBeInTheDocument();
      await screen.findByTestId("settings-config");
      expect(formRenders.length).toBeGreaterThan(0);
      for (const rendered of formRenders) {
        expect(rendered).toEqual(live);
      }
    });

    it("uses DB settings for a provider that is not current", async () => {
      const provider: Provider = {
        id: "relay",
        name: "Relay",
        settingsConfig: {
          env: { ANTHROPIC_BASE_URL: "https://db.example.com" },
        },
      };
      apiMocks.getCurrent.mockResolvedValue("another");

      render(
        <EditProviderDialog
          open
          provider={provider}
          onOpenChange={vi.fn()}
          onSubmit={vi.fn()}
          appId="claude"
        />,
      );

      await screen.findByTestId("settings-config");
      expect(formRenders[0]).toEqual(provider.settingsConfig);
      expect(apiMocks.getLiveProviderSettings).not.toHaveBeenCalled();
    });

    it("falls back to DB when getCurrent rejects", async () => {
      const unhandled = vi.fn();
      process.on("unhandledRejection", unhandled);
      try {
        const provider: Provider = {
          id: "relay",
          name: "Relay",
          settingsConfig: { name: "relay", base_url: "https://db.example.com" },
        };
        apiMocks.getCurrent.mockRejectedValue(new Error("ipc failed"));

        render(
          <EditProviderDialog
            open
            provider={provider}
            onOpenChange={vi.fn()}
            onSubmit={vi.fn()}
            appId="hermes"
          />,
        );

        await screen.findByTestId("settings-config");
        expect(settingsShown()).toEqual(provider.settingsConfig);
        expect(
          screen.getByRole("button", { name: "common.save" }),
        ).toBeEnabled();
        // Let any stray rejection surface before checking
        await new Promise((resolve) => setTimeout(resolve, 0));
        expect(unhandled).not.toHaveBeenCalled();
      } finally {
        process.off("unhandledRejection", unhandled);
      }
    });

    it.each([
      ["a string", "not-an-object"],
      ["null", null],
      ["an array", [1, 2]],
    ])(
      "falls back to DB when live settings are not an object (%s)",
      async (_label, liveValue) => {
        const provider: Provider = {
          id: "relay",
          name: "Relay",
          settingsConfig: {
            env: { ANTHROPIC_BASE_URL: "https://db.example.com" },
          },
        };
        apiMocks.getCurrent.mockResolvedValue("relay");
        apiMocks.getLiveProviderSettings.mockResolvedValue(liveValue);

        render(
          <EditProviderDialog
            open
            provider={provider}
            onOpenChange={vi.fn()}
            onSubmit={vi.fn()}
            appId="claude"
          />,
        );

        await screen.findByTestId("settings-config");
        expect(formRenders[0]).toEqual(provider.settingsConfig);
      },
    );

    it("falls back to DB when the openclaw live read rejects", async () => {
      const provider: Provider = {
        id: "relay",
        name: "Relay",
        settingsConfig: { baseUrl: "https://db.example.com/v1" },
      };
      apiMocks.getOpenClawLiveProvider.mockRejectedValue(new Error("missing"));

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
      expect(formRenders[0]).toEqual(provider.settingsConfig);
    });

    it("takeover and opencode render the form synchronously", () => {
      const provider: Provider = {
        id: "relay",
        name: "Relay",
        settingsConfig: {
          env: { ANTHROPIC_BASE_URL: "https://db.example.com" },
        },
      };
      apiMocks.getCurrent.mockReturnValue(new Promise(() => {}));

      // The very first render pass (no effects run): form, never a spinner.
      const firstFrame = (props: {
        appId: "claude" | "opencode";
        isProxyTakeover?: boolean;
      }) =>
        renderToStaticMarkup(
          <EditProviderDialog
            open
            provider={provider}
            onOpenChange={vi.fn()}
            onSubmit={vi.fn()}
            {...props}
          />,
        );
      for (const markup of [
        firstFrame({ appId: "claude", isProxyTakeover: true }),
        firstFrame({ appId: "opencode" }),
      ]) {
        expect(markup).toContain('data-testid="settings-config"');
        expect(markup).not.toContain('role="status"');
      }
      // Whereas an app that reads live starts with the spinner
      expect(firstFrame({ appId: "claude" })).toContain('role="status"');

      const { unmount } = render(
        <EditProviderDialog
          open
          provider={provider}
          onOpenChange={vi.fn()}
          onSubmit={vi.fn()}
          appId="claude"
          isProxyTakeover
        />,
      );
      expect(screen.getByTestId("settings-config")).toBeInTheDocument();
      expect(
        screen.queryByRole("status", { name: "common.loading" }),
      ).not.toBeInTheDocument();
      unmount();

      render(
        <EditProviderDialog
          open
          provider={{ ...provider, settingsConfig: { npm: "x", models: {} } }}
          onOpenChange={vi.fn()}
          onSubmit={vi.fn()}
          appId="opencode"
        />,
      );
      expect(screen.getByTestId("settings-config")).toBeInTheDocument();
      expect(
        screen.queryByRole("status", { name: "common.loading" }),
      ).not.toBeInTheDocument();
      expect(apiMocks.getCurrent).not.toHaveBeenCalled();
    });

    it("a panel closed during the load never mounts the form", async () => {
      panelMock.renderWhileClosing = true;
      const provider: Provider = {
        id: "relay",
        name: "Relay",
        settingsConfig: { baseUrl: "https://db.example.com/v1" },
      };
      const pending = deferred<unknown>();
      apiMocks.getOpenClawLiveProvider.mockReturnValue(pending.promise);
      const props = {
        provider,
        onOpenChange: vi.fn(),
        onSubmit: vi.fn(),
        appId: "openclaw" as const,
      };

      const { rerender } = render(<EditProviderDialog open {...props} />);
      expect(
        screen.getByRole("status", { name: "common.loading" }),
      ).toBeInTheDocument();

      // Closing (exit animation) keeps the spinner instead of the DB form
      rerender(<EditProviderDialog open={false} {...props} />);
      pending.resolve({ baseUrl: "https://live.example.com/v1" });
      await new Promise((resolve) => setTimeout(resolve, 0));
      expect(
        screen.getByRole("status", { name: "common.loading" }),
      ).toBeInTheDocument();
      expect(formRenders).toHaveLength(0);
    });

    it("a panel closed after the load keeps the form, not the spinner", async () => {
      panelMock.renderWhileClosing = true;
      const provider: Provider = {
        id: "relay",
        name: "Relay",
        settingsConfig: { baseUrl: "https://db.example.com/v1" },
      };
      apiMocks.getOpenClawLiveProvider.mockResolvedValue({
        baseUrl: "https://live.example.com/v1",
      });
      const props = {
        provider,
        onOpenChange: vi.fn(),
        onSubmit: vi.fn(),
        appId: "openclaw" as const,
      };

      const { rerender } = render(<EditProviderDialog open {...props} />);
      await screen.findByTestId("settings-config");

      // Closing resets the live state, but the closing panel keeps the form
      rerender(<EditProviderDialog open={false} {...props} />);
      await new Promise((resolve) => setTimeout(resolve, 0));
      expect(screen.getByTestId("settings-config")).toBeInTheDocument();
      expect(
        screen.queryByRole("status", { name: "common.loading" }),
      ).not.toBeInTheDocument();
    });
  });
  describe("unsaved-changes guard and Mod+S", () => {
    const opencodeProvider: Provider = {
      id: "relay",
      name: "Relay",
      settingsConfig: { npm: "x", models: {} },
    };

    it("passes isDirty from onDirtyChange to the panel", () => {
      const props = {
        provider: opencodeProvider,
        onOpenChange: vi.fn(),
        onSubmit: vi.fn(),
        appId: "opencode" as const,
      };
      const { rerender } = render(<EditProviderDialog open {...props} />);
      expect(screen.getByTestId("panel-dirty").textContent).toBe("false");

      fireEvent.click(screen.getByRole("button", { name: "mark-dirty" }));
      expect(screen.getByTestId("panel-dirty").textContent).toBe("true");
      fireEvent.click(screen.getByRole("button", { name: "mark-clean" }));
      expect(screen.getByTestId("panel-dirty").textContent).toBe("false");

      // Reset when the panel is closed and opened again
      fireEvent.click(screen.getByRole("button", { name: "mark-dirty" }));
      rerender(<EditProviderDialog open={false} {...props} />);
      rerender(<EditProviderDialog open {...props} />);
      expect(screen.getByTestId("panel-dirty").textContent).toBe("false");
    });

    it("onSave submits the provider form", async () => {
      const handleSubmit = vi.fn().mockResolvedValue(undefined);
      const handleOpenChange = vi.fn();
      render(
        <EditProviderDialog
          open
          provider={opencodeProvider}
          onOpenChange={handleOpenChange}
          onSubmit={handleSubmit}
          appId="opencode"
        />,
      );
      fireEvent.click(screen.getByRole("button", { name: "mark-dirty" }));
      expect(screen.getByTestId("panel-save-disabled").textContent).toBe(
        "false",
      );

      fireEvent.click(screen.getByRole("button", { name: "panel-mod-s" }));
      await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));
      expect(handleSubmit.mock.calls[0][0].provider.id).toBe("relay");
      // A successful save closes directly (no discard prompt)
      expect(handleOpenChange).toHaveBeenCalledWith(false);
    });

    it("Mod+S is disabled while submitting", () => {
      render(
        <EditProviderDialog
          open
          provider={opencodeProvider}
          onOpenChange={vi.fn()}
          onSubmit={vi.fn()}
          appId="opencode"
        />,
      );
      fireEvent.click(screen.getByRole("button", { name: "mark-submitting" }));
      expect(screen.getByTestId("panel-save-disabled").textContent).toBe(
        "true",
      );
      expect(
        screen.getByRole("button", { name: "common.save" }),
      ).toBeDisabled();
    });

    it("Mod+S is disabled while the live config loads", async () => {
      apiMocks.getOpenClawLiveProvider.mockReturnValue(new Promise(() => {}));
      const handleSubmit = vi.fn();
      render(
        <EditProviderDialog
          open
          provider={{ ...opencodeProvider, settingsConfig: {} }}
          onOpenChange={vi.fn()}
          onSubmit={handleSubmit}
          appId="openclaw"
        />,
      );
      expect(screen.getByTestId("panel-save-disabled").textContent).toBe(
        "true",
      );
      // No form is mounted yet, so the shortcut is a no-op anyway
      fireEvent.click(screen.getByRole("button", { name: "panel-mod-s" }));
      await new Promise((resolve) => setTimeout(resolve, 0));
      expect(handleSubmit).not.toHaveBeenCalled();
    });
  });
});
