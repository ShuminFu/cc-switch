import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { DeepLinkImportDialog } from "@/components/DeepLinkImportDialog";
import type { DeepLinkImportRequest } from "@/lib/api/deeplink";
import { emitTauriEvent } from "../msw/tauriMocks";
import { createTestQueryClient } from "../utils/testQueryClient";

const deeplinkMock = vi.hoisted(() => ({
  mergeDeeplinkConfig: vi.fn(),
  importFromDeeplink: vi.fn(),
  takePendingDeeplink: vi.fn(),
}));
vi.mock("@/lib/api/deeplink", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/api/deeplink")>()),
  deeplinkApi: deeplinkMock,
}));

const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  info: vi.fn(),
  warning: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMock }));

vi.mock("@/components/ProviderIcon", () => ({
  ProviderIcon: ({ icon }: { icon?: string }) => (
    <span data-testid="provider-icon">{icon}</span>
  ),
}));

const providerRequest = (
  extra: Partial<DeepLinkImportRequest> = {},
): DeepLinkImportRequest => ({
  version: "v1",
  resource: "provider",
  app: "claude",
  name: "Relay",
  homepage: "https://relay.example.com",
  endpoint: "https://a.example.com,https://b.example.com",
  apiKey: "sk-abcdefgh",
  ...extra,
});

function renderDialog() {
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <DeepLinkImportDialog />
    </QueryClientProvider>,
  );
}

async function receive(request: DeepLinkImportRequest) {
  // listen() resolves asynchronously; let the subscription register first.
  await act(async () => {
    await new Promise((r) => setTimeout(r, 0));
  });
  await act(async () => {
    emitTauriEvent("deeplink-import", request);
    await new Promise((r) => setTimeout(r, 0));
  });
}

const b64 = (value: unknown) => btoa(JSON.stringify(value));

beforeEach(() => {
  deeplinkMock.mergeDeeplinkConfig.mockReset();
  deeplinkMock.mergeDeeplinkConfig.mockImplementation(async (r) => r);
  deeplinkMock.importFromDeeplink.mockReset();
  deeplinkMock.takePendingDeeplink.mockReset();
  deeplinkMock.takePendingDeeplink.mockResolvedValue(null);
  Object.values(toastMock).forEach((fn) => fn.mockReset());
});

describe("DeepLinkImportDialog", () => {
  it("opens for the deep link the app was launched with (cold start)", async () => {
    deeplinkMock.takePendingDeeplink.mockResolvedValue({
      kind: "import",
      request: providerRequest({ name: "Cold Start" }),
    });
    renderDialog();
    expect(await screen.findByText("Cold Start")).toBeInTheDocument();
    expect(deeplinkMock.takePendingDeeplink).toHaveBeenCalledTimes(1);
  });

  it("shows an error toast for a malformed launch deep link", async () => {
    deeplinkMock.takePendingDeeplink.mockResolvedValue({
      kind: "error",
      url: "ccswitch://v1/import",
      error: "bad resource",
    });
    renderDialog();
    await waitFor(() => expect(toastMock.error).toHaveBeenCalledTimes(1));
    expect(toastMock.error.mock.calls[0][1]).toEqual({
      description: "bad resource",
    });
  });

  it("shows a provider request with masked key and all endpoints", async () => {
    renderDialog();
    await receive(providerRequest());

    expect(screen.getByText("deeplink.confirmImport")).toBeInTheDocument();
    expect(screen.getByText("Relay")).toBeInTheDocument();
    expect(screen.getByText(/https:\/\/a\.example\.com/)).toBeInTheDocument();
    expect(screen.getByText(/https:\/\/b\.example\.com/)).toBeInTheDocument();
    expect(screen.getByText(`sk-a${"*".repeat(20)}`)).toBeInTheDocument();
    expect(screen.queryByText("sk-abcdefgh")).not.toBeInTheDocument();
  });

  it("imports a provider and closes", async () => {
    deeplinkMock.importFromDeeplink.mockResolvedValue({
      type: "provider",
      id: "p1",
    });
    renderDialog();
    await receive(providerRequest());

    fireEvent.click(screen.getByRole("button", { name: "deeplink.import" }));

    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "deeplink.importSuccess",
        expect.objectContaining({ closeButton: true }),
      ),
    );
    expect(deeplinkMock.importFromDeeplink).toHaveBeenCalledWith(
      providerRequest(),
    );
    await waitFor(() =>
      expect(
        screen.queryByText("deeplink.confirmImport"),
      ).not.toBeInTheDocument(),
    );
  });

  it("merges an embedded config and masks its secrets", async () => {
    const config = b64({
      env: {
        ANTHROPIC_AUTH_TOKEN: "sk-secret-token-1234",
        ANTHROPIC_MODEL: "claude-sonnet",
      },
    });
    const request = providerRequest({ config });
    deeplinkMock.mergeDeeplinkConfig.mockResolvedValue(request);
    renderDialog();
    await receive(request);

    expect(deeplinkMock.mergeDeeplinkConfig).toHaveBeenCalledWith(request);
    expect(screen.getByText("deeplink.configEmbedded")).toBeInTheDocument();
    expect(screen.getByText(`sk-secre${"*".repeat(12)}`)).toBeInTheDocument();
    expect(screen.getByText("claude-sonnet")).toBeInTheDocument();
  });

  it("falls back to the raw request when merging the config fails", async () => {
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    deeplinkMock.mergeDeeplinkConfig.mockRejectedValue(new Error("bad url"));
    renderDialog();
    await receive(providerRequest({ configUrl: "https://cfg.example.com" }));

    expect(toastMock.error).toHaveBeenCalledWith("deeplink.configMergeError", {
      description: "bad url",
    });
    expect(screen.getByText("Relay")).toBeInTheDocument();
    error.mockRestore();
  });

  it("broadcasts prompt imports for the prompt panel", async () => {
    deeplinkMock.importFromDeeplink.mockResolvedValue({
      type: "prompt",
      id: "x",
    });
    const listener = vi.fn();
    window.addEventListener("prompt-imported", listener);
    renderDialog();
    await receive({
      version: "v1",
      resource: "prompt",
      app: "codex",
      name: "Reviewer",
      content: btoa("hello"),
    });

    expect(screen.getByText("deeplink.importPrompt")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "deeplink.import" }));

    await waitFor(() => expect(listener).toHaveBeenCalledTimes(1));
    expect((listener.mock.calls[0][0] as CustomEvent).detail).toEqual({
      app: "codex",
    });
    window.removeEventListener("prompt-imported", listener);
  });

  it("warns about partially failed MCP imports (also without a type tag)", async () => {
    deeplinkMock.importFromDeeplink.mockResolvedValue({
      importedCount: 1,
      importedIds: ["a"],
      failed: [{ id: "b", error: "bad" }],
      skippedExisting: ["c"],
    });
    renderDialog();
    await receive({
      version: "v1",
      resource: "mcp",
      apps: "claude",
      config: b64({ mcpServers: {} }),
    });
    fireEvent.click(screen.getByRole("button", { name: "deeplink.import" }));

    await waitFor(() =>
      expect(toastMock.warning).toHaveBeenCalledWith(
        "deeplink.mcpPartialSuccess",
        expect.any(Object),
      ),
    );
    expect(toastMock.info).toHaveBeenCalledWith("deeplink.mcp.skippedExisting");
  });

  it("keeps the dialog open when the import fails", async () => {
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    deeplinkMock.importFromDeeplink.mockRejectedValue(new Error("db locked"));
    renderDialog();
    await receive(providerRequest());

    fireEvent.click(screen.getByRole("button", { name: "deeplink.import" }));

    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith("deeplink.importError", {
        description: "db locked",
      }),
    );
    expect(screen.getByText("deeplink.confirmImport")).toBeInTheDocument();
    error.mockRestore();
  });

  it("closes on cancel without importing", async () => {
    renderDialog();
    await receive(providerRequest());
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    await waitFor(() =>
      expect(
        screen.queryByText("deeplink.confirmImport"),
      ).not.toBeInTheDocument(),
    );
    expect(deeplinkMock.importFromDeeplink).not.toHaveBeenCalled();
  });

  it("reports deep link parse errors", async () => {
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    renderDialog();
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0));
    });
    act(() =>
      emitTauriEvent("deeplink-error", {
        url: "ccswitch://bad",
        error: "unknown resource",
      }),
    );
    expect(toastMock.error).toHaveBeenCalledWith("deeplink.parseError", {
      description: "unknown resource",
    });
    error.mockRestore();
  });
});
