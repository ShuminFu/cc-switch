import { render, screen, waitFor, act } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { DeepLinkImportDialog } from "@/components/DeepLinkImportDialog";
import type { DeepLinkImportRequest } from "@/lib/api/deeplink";
import { emitTauriEvent } from "../msw/tauriMocks";
import { createTestQueryClient } from "../utils/testQueryClient";

const deeplinkApi = vi.hoisted(() => ({
  mergeDeeplinkConfig: vi.fn(),
  importFromDeeplink: vi.fn(),
  parseDeeplink: vi.fn(),
}));
const toastSuccess = vi.fn();
const toastError = vi.fn();
const toastWarning = vi.fn();

vi.mock("@/lib/api/deeplink", () => ({ deeplinkApi }));

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: (...args: unknown[]) => toastError(...args),
    warning: (...args: unknown[]) => toastWarning(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && Object.keys(opts).length ? `${key}|${JSON.stringify(opts)}` : key,
  }),
}));

const b64 = (value: unknown) =>
  btoa(String.fromCharCode(...new TextEncoder().encode(JSON.stringify(value))));

function renderDialog() {
  const queryClient = createTestQueryClient();
  const invalidate = vi.spyOn(queryClient, "invalidateQueries");
  render(
    <QueryClientProvider client={queryClient}>
      <DeepLinkImportDialog />
    </QueryClientProvider>,
  );
  return { queryClient, invalidate };
}

async function emitImport(request: DeepLinkImportRequest) {
  // `listen` registers asynchronously; retry until the dialog reacts.
  await waitFor(async () => {
    await act(async () => {
      emitTauriEvent("deeplink-import", request);
    });
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });
}

describe("DeepLinkImportDialog", () => {
  beforeEach(() => {
    Object.values(deeplinkApi).forEach((fn) => fn.mockReset());
    deeplinkApi.mergeDeeplinkConfig.mockImplementation(async (r) => r);
    vi.spyOn(console, "error").mockImplementation(() => {});
  });

  describe("provider", () => {
    const providerRequest: DeepLinkImportRequest = {
      version: "v1",
      resource: "provider",
      app: "claude",
      name: "Acme Relay",
      homepage: "https://acme.example",
      endpoint: "https://api.acme.example,https://backup.acme.example",
      apiKey: "sk-abcdefghijklmnop",
      sonnetModel: "claude-sonnet",
      notes: "team key",
    };

    it("shows the provider details with the API key masked", async () => {
      renderDialog();
      await emitImport(providerRequest);

      expect(screen.getByText("deeplink.confirmImport")).toBeInTheDocument();
      expect(screen.getByText("Acme Relay")).toBeInTheDocument();
      expect(screen.getByText("https://acme.example")).toBeInTheDocument();
      expect(screen.getByText("claude-sonnet")).toBeInTheDocument();
      expect(screen.getByText("team key")).toBeInTheDocument();
      expect(
        screen.getByText("(deeplink.primaryEndpoint)"),
      ).toBeInTheDocument();
      expect(screen.getByText(/backup\.acme\.example/)).toBeInTheDocument();
      expect(screen.getByText(`sk-a${"*".repeat(20)}`)).toBeInTheDocument();
      expect(screen.queryByText("sk-abcdefghijklmnop")).not.toBeInTheDocument();
      expect(deeplinkApi.mergeDeeplinkConfig).not.toHaveBeenCalled();
    });

    it("imports the provider, refreshes its list and closes", async () => {
      deeplinkApi.importFromDeeplink.mockResolvedValue({
        type: "provider",
        id: "p1",
      });
      const { invalidate } = renderDialog();
      await emitImport(providerRequest);

      await userEvent.click(
        screen.getByRole("button", { name: "deeplink.import" }),
      );

      await waitFor(() =>
        expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
      );
      expect(deeplinkApi.importFromDeeplink).toHaveBeenCalledWith(
        providerRequest,
      );
      expect(invalidate).toHaveBeenCalledWith({
        queryKey: ["providers", "claude"],
      });
      expect(toastSuccess).toHaveBeenCalledWith(
        "deeplink.importSuccess",
        expect.objectContaining({
          description: expect.stringContaining("Acme Relay"),
        }),
      );
    });

    it("keeps the dialog open and reports import errors", async () => {
      deeplinkApi.importFromDeeplink.mockRejectedValue(new Error("dup name"));
      renderDialog();
      await emitImport(providerRequest);

      await userEvent.click(
        screen.getByRole("button", { name: "deeplink.import" }),
      );

      await waitFor(() =>
        expect(toastError).toHaveBeenCalledWith("deeplink.importError", {
          description: "dup name",
        }),
      );
      expect(screen.getByRole("dialog")).toBeInTheDocument();
      expect(
        screen.getByRole("button", { name: "deeplink.import" }),
      ).toBeEnabled();
    });

    it("merges embedded config and masks secrets in the preview", async () => {
      const request: DeepLinkImportRequest = {
        ...providerRequest,
        config: b64({
          env: {
            ANTHROPIC_AUTH_TOKEN: "secret-token-value-123",
            ANTHROPIC_BASE_URL: "https://cfg.example",
          },
        }),
        configFormat: "json",
      };
      renderDialog();
      await emitImport(request);

      expect(deeplinkApi.mergeDeeplinkConfig).toHaveBeenCalledWith(request);
      expect(screen.getByText("deeplink.configEmbedded")).toBeInTheDocument();
      expect(screen.getByText("https://cfg.example")).toBeInTheDocument();
      expect(screen.getByText(`secret-t${"*".repeat(12)}`)).toBeInTheDocument();
      expect(
        screen.queryByText("secret-token-value-123"),
      ).not.toBeInTheDocument();
    });

    it("falls back to the raw request when merging config fails", async () => {
      deeplinkApi.mergeDeeplinkConfig.mockRejectedValue(new Error("bad url"));
      renderDialog();
      await emitImport({
        ...providerRequest,
        configUrl: "https://cfg.example/x.json",
      });

      expect(toastError).toHaveBeenCalledWith("deeplink.configMergeError", {
        description: "bad url",
      });
      expect(screen.getByText("deeplink.configRemote")).toBeInTheDocument();
      expect(
        screen.getByText("https://cfg.example/x.json"),
      ).toBeInTheDocument();
    });

    it("closes without importing on cancel", async () => {
      renderDialog();
      await emitImport(providerRequest);

      await userEvent.click(
        screen.getByRole("button", { name: "common.cancel" }),
      );

      await waitFor(() =>
        expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
      );
      expect(deeplinkApi.importFromDeeplink).not.toHaveBeenCalled();
    });
  });

  describe("mcp", () => {
    const mcpRequest: DeepLinkImportRequest = {
      version: "v1",
      resource: "mcp",
      apps: "claude,codex",
      config: b64({
        mcpServers: {
          fetch: { command: "uvx", args: ["mcp-server-fetch"] },
          remote: { type: "http", url: "https://mcp.example/sse" },
        },
      }),
    };

    it("previews the servers and target apps", async () => {
      renderDialog();
      await emitImport(mcpRequest);

      expect(screen.getByText("deeplink.importMcp")).toBeInTheDocument();
      expect(screen.getByText("fetch")).toBeInTheDocument();
      expect(screen.getByText(/uvx mcp-server-fetch/)).toBeInTheDocument();
      expect(
        screen.getByText(/https:\/\/mcp\.example\/sse/),
      ).toBeInTheDocument();
      expect(screen.getByText("claude")).toBeInTheDocument();
      expect(screen.getByText("codex")).toBeInTheDocument();
    });

    it("refreshes MCP caches and reports a full success", async () => {
      deeplinkApi.importFromDeeplink.mockResolvedValue({
        type: "mcp",
        importedCount: 2,
        importedIds: ["fetch", "remote"],
        failed: [],
      });
      const { invalidate } = renderDialog();
      await emitImport(mcpRequest);

      await userEvent.click(
        screen.getByRole("button", { name: "deeplink.import" }),
      );

      await waitFor(() =>
        expect(toastSuccess).toHaveBeenCalledWith(
          "deeplink.mcpImportSuccess",
          expect.objectContaining({
            description: 'deeplink.mcpImportSuccessDescription|{"count":2}',
          }),
        ),
      );
      expect(invalidate).toHaveBeenCalledWith({
        queryKey: ["mcp", "all"],
        refetchType: "all",
      });
    });

    it("warns on partial success, also for results without a type", async () => {
      deeplinkApi.importFromDeeplink.mockResolvedValue({
        importedCount: 1,
        importedIds: ["fetch"],
        failed: [{ id: "remote", error: "invalid url" }],
      });
      renderDialog();
      await emitImport(mcpRequest);

      await userEvent.click(
        screen.getByRole("button", { name: "deeplink.import" }),
      );

      await waitFor(() =>
        expect(toastWarning).toHaveBeenCalledWith(
          "deeplink.mcpPartialSuccess",
          {
            description:
              'deeplink.mcpPartialSuccessDescription|{"success":1,"failed":1}',
          },
        ),
      );
    });
  });

  describe("profile", () => {
    it("asks to confirm activation with the scope and does not merge config", async () => {
      deeplinkApi.importFromDeeplink.mockResolvedValue({
        type: "profile",
        action: "activate",
        id: "work",
      });
      const request: DeepLinkImportRequest = {
        version: "v1",
        resource: "profile",
        action: "activate",
        name: "Work",
        scope: "codex",
        config: b64({ shared: true }),
      };
      const { invalidate } = renderDialog();
      await emitImport(request);

      expect(
        screen.getByText("deeplink.profileActivateTitle"),
      ).toBeInTheDocument();
      expect(
        screen.getByText(
          'deeplink.profileActivateDescription|{"name":"Work","scope":"codex"}',
        ),
      ).toBeInTheDocument();
      expect(deeplinkApi.mergeDeeplinkConfig).not.toHaveBeenCalled();
      // The provider preview (API key, endpoint, warning) is not shown.
      expect(screen.queryByText("deeplink.apiKey")).not.toBeInTheDocument();

      await userEvent.click(
        screen.getByRole("button", { name: "deeplink.import" }),
      );

      await waitFor(() =>
        expect(deeplinkApi.importFromDeeplink).toHaveBeenCalledWith(request),
      );
      await waitFor(() =>
        expect(toastSuccess).toHaveBeenCalledWith(
          'deeplink.profileActivated|{"name":"Work"}',
          { description: undefined, closeButton: true },
        ),
      );
      expect(invalidate).toHaveBeenCalledWith({ queryKey: ["profiles"] });
    });

    it("confirms a profile import and surfaces backend warnings", async () => {
      deeplinkApi.importFromDeeplink.mockResolvedValue({
        type: "profile",
        action: "import",
        id: "shared",
        name: "Shared Team",
        warnings: ["provider x missing", "mcp y skipped"],
      });
      renderDialog();
      await emitImport({
        version: "v1",
        resource: "profile",
        action: "import",
        name: "Shared Team",
        config: b64({ shared: true }),
      });

      expect(
        screen.getByText("deeplink.profileImportTitle"),
      ).toBeInTheDocument();
      expect(
        screen.getByText(
          'deeplink.profileImportDescription|{"name":"Shared Team"}',
        ),
      ).toBeInTheDocument();

      await userEvent.click(
        screen.getByRole("button", { name: "deeplink.import" }),
      );

      await waitFor(() =>
        expect(toastSuccess).toHaveBeenCalledWith(
          'deeplink.profileImported|{"name":"Shared Team"}',
          {
            description: "provider x missing\nmcp y skipped",
            closeButton: true,
          },
        ),
      );
    });
  });

  it("toasts deep link parse errors", async () => {
    renderDialog();
    await waitFor(async () => {
      await act(async () => {
        emitTauriEvent("deeplink-error", {
          url: "ccswitch://bad",
          error: "unsupported version",
        });
      });
      expect(toastError).toHaveBeenCalledWith("deeplink.parseError", {
        description: "unsupported version",
      });
    });
  });
});
