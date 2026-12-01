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
  const client = createTestQueryClient();
  render(
    <QueryClientProvider client={client}>
      <DeepLinkImportDialog />
    </QueryClientProvider>,
  );
  return client;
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

  it("lists command fields the backend removed from the link's config", async () => {
    deeplinkMock.mergeDeeplinkConfig.mockImplementation(async (r) => ({
      ...r,
      removedFields: ["hooks", "config.mcp_servers"],
    }));
    renderDialog();
    await receive(providerRequest({ config: b64({ env: {} }) }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("deeplink.removedFieldsTitle");
    expect(alert).toHaveTextContent("hooks");
    expect(alert).toHaveTextContent("config.mcp_servers");
  });

  it("shows no removed-fields notice for a clean link", async () => {
    renderDialog();
    await receive(providerRequest());
    expect(screen.queryByText("deeplink.removedFieldsTitle")).toBeNull();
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

  it("asks before fetching a remote config, then fetches on consent (UX-09)", async () => {
    const request = providerRequest({
      configUrl: "https://cfg.example.com/relay.json",
    });
    const merged = providerRequest({
      configUrl: "https://cfg.example.com/relay.json",
      config: b64({ env: { ANTHROPIC_MODEL: "remote-model" } }),
    });
    deeplinkMock.mergeDeeplinkConfig.mockResolvedValue(merged);
    deeplinkMock.importFromDeeplink.mockResolvedValue({ type: "provider" });
    renderDialog();
    await receive(request);

    // nothing fetched yet; the host is named; import is blocked
    expect(deeplinkMock.mergeDeeplinkConfig).not.toHaveBeenCalled();
    expect(screen.getByText("deeplink.remoteFetchConsent")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "deeplink.import" }),
    ).toBeDisabled();

    fireEvent.click(
      screen.getByRole("button", { name: "deeplink.fetchRemoteConfig" }),
    );
    expect(deeplinkMock.mergeDeeplinkConfig).toHaveBeenCalledWith(request);
    expect(await screen.findByText("remote-model")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "deeplink.import" }));
    await waitFor(() =>
      expect(deeplinkMock.importFromDeeplink).toHaveBeenCalledWith(merged),
    );
  });

  it("names the remote host in the consent message (UX-09)", async () => {
    const { default: i18n } = await import("i18next");
    const spy = vi.spyOn(i18n, "t");
    renderDialog();
    await receive(
      providerRequest({ configUrl: "https://cfg.example.com:8443/a.json" }),
    );
    expect(
      spy.mock.calls.some(
        ([key, opts]) =>
          key === "deeplink.remoteFetchConsent" &&
          (opts as { host?: string })?.host === "cfg.example.com:8443",
      ),
    ).toBe(true);
    spy.mockRestore();
  });

  it("blocks import when merging fails unless the user drops the config (UX-09)", async () => {
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    deeplinkMock.mergeDeeplinkConfig.mockRejectedValue(new Error("bad url"));
    deeplinkMock.importFromDeeplink.mockResolvedValue({ type: "provider" });
    renderDialog();
    await receive(
      providerRequest({ config: b64({ env: {} }), configFormat: "json" }),
    );

    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "deeplink.configMergeError",
        { description: "bad url" },
      ),
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      "deeplink.configMergeBlocked",
    );
    const importButton = screen.getByRole("button", {
      name: "deeplink.import",
    });
    expect(importButton).toBeDisabled();
    fireEvent.click(importButton);
    expect(deeplinkMock.importFromDeeplink).not.toHaveBeenCalled();

    fireEvent.click(
      screen.getByRole("button", { name: "deeplink.importWithoutConfig" }),
    );
    await waitFor(() =>
      expect(deeplinkMock.importFromDeeplink).toHaveBeenCalledTimes(1),
    );
    const imported = deeplinkMock.importFromDeeplink.mock.calls[0][0];
    expect(imported.config).toBeUndefined();
    expect(imported.configUrl).toBeUndefined();
    expect(imported.name).toBe("Relay");
    error.mockRestore();
  });

  it("queues a second link instead of overwriting the open one (UX-09)", async () => {
    deeplinkMock.importFromDeeplink.mockResolvedValue({ type: "provider" });
    renderDialog();
    await receive(providerRequest({ name: "First" }));
    await receive(providerRequest({ name: "Second" }));
    await receive(providerRequest({ name: "Second" })); // duplicate: ignored

    expect(screen.getByText("First")).toBeInTheDocument();
    expect(screen.queryByText("Second")).toBeNull();
    expect(screen.getByTestId("deeplink-queue")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "deeplink.import" }));
    await waitFor(() =>
      expect(deeplinkMock.importFromDeeplink).toHaveBeenCalledWith(
        providerRequest({ name: "First" }),
      ),
    );
    expect(await screen.findByText("Second")).toBeInTheDocument();
    expect(screen.queryByTestId("deeplink-queue")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    await waitFor(() =>
      expect(screen.queryByText("Second")).not.toBeInTheDocument(),
    );
    expect(deeplinkMock.importFromDeeplink).toHaveBeenCalledTimes(1);
  });

  it("refreshes the imported app's prompts through react-query (REF-27)", async () => {
    deeplinkMock.importFromDeeplink.mockResolvedValue({
      type: "prompt",
      id: "x",
    });
    const listener = vi.fn();
    window.addEventListener("prompt-imported", listener);
    const client = renderDialog();
    const invalidate = vi.spyOn(client, "invalidateQueries");
    await receive({
      version: "v1",
      resource: "prompt",
      app: "codex",
      name: "Reviewer",
      content: btoa("hello"),
    });

    expect(screen.getByText("deeplink.importPrompt")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "deeplink.import" }));

    await waitFor(() =>
      expect(invalidate).toHaveBeenCalledWith({
        queryKey: ["prompts", "codex"],
      }),
    );
    // no window CustomEvent any more
    expect(listener).not.toHaveBeenCalled();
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

  // REF-26: behaviour pinned before the dialog was split into a state hook
  // and presentational parts.
  it("shows the Claude model fields, notes and usage script details", async () => {
    renderDialog();
    await receive(
      providerRequest({
        haikuModel: "haiku-x",
        sonnetModel: "sonnet-x",
        opusModel: "opus-x",
        model: "multi-x",
        notes: "team relay",
        usageScript: btoa("return 1"),
        usageEnabled: false,
        usageApiKey: "usage-key-123",
        usageBaseUrl: "https://usage.example.com",
        usageAutoInterval: 15,
      }),
    );

    for (const text of [
      "deeplink.haikuModel",
      "haiku-x",
      "deeplink.sonnetModel",
      "sonnet-x",
      "deeplink.opusModel",
      "opus-x",
      "deeplink.multiModel",
      "multi-x",
      "team relay",
      "deeplink.usageScriptDisabled",
      `usag${"*".repeat(12)}`,
      "https://usage.example.com",
      "deeplink.usageAutoIntervalValue",
    ]) {
      expect(screen.getByText(text)).toBeInTheDocument();
    }
  });

  it("shows a Codex config preview with masked auth and the TOML", async () => {
    const config = b64({
      auth: { OPENAI_API_KEY: "sk-codex-secret-999" },
      config: 'model = "gpt-x"',
    });
    const request = providerRequest({ app: "codex", config, model: "gpt-x" });
    deeplinkMock.mergeDeeplinkConfig.mockResolvedValue(request);
    renderDialog();
    await receive(request);

    expect(screen.getByText("deeplink.model")).toBeInTheDocument();
    expect(screen.getByText(`sk-codex${"*".repeat(12)}`)).toBeInTheDocument();
    expect(screen.getByText('model = "gpt-x"')).toBeInTheDocument();
    expect(screen.queryByText("sk-codex-secret-999")).not.toBeInTheDocument();
  });

  it("shows a Gemini config preview with masked keys", async () => {
    const config = b64({
      GEMINI_API_KEY: "gm-secret-key-0001",
      GEMINI_MODEL: "gemini-x",
    });
    const request = providerRequest({ app: "gemini", config });
    deeplinkMock.mergeDeeplinkConfig.mockResolvedValue(request);
    renderDialog();
    await receive(request);

    expect(screen.getByText(`gm-secre${"*".repeat(12)}`)).toBeInTheDocument();
    expect(screen.getByText("gemini-x")).toBeInTheDocument();
  });

  it("imports a skill and refreshes the skills list", async () => {
    deeplinkMock.importFromDeeplink.mockResolvedValue({
      type: "skill",
      key: "owner/repo:skill",
    });
    const client = renderDialog();
    const refetch = vi.spyOn(client, "refetchQueries");
    await receive({
      version: "v1",
      resource: "skill",
      repo: "owner/repo",
      directory: "skills/x",
      branch: "main",
    });

    expect(screen.getByText("deeplink.importSkill")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "deeplink.import" }));

    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "deeplink.skillImportSuccess",
        expect.objectContaining({ closeButton: true }),
      ),
    );
    expect(refetch).toHaveBeenCalledWith({
      queryKey: ["skills"],
      type: "all",
    });
  });

  it("reports a fully successful MCP import", async () => {
    deeplinkMock.importFromDeeplink.mockResolvedValue({
      type: "mcp",
      importedCount: 2,
      importedIds: ["a", "b"],
      failed: [],
    });
    renderDialog();
    await receive({
      version: "v1",
      resource: "mcp",
      apps: "claude,codex",
      config: b64({ mcpServers: { a: {}, b: {} } }),
    });

    expect(screen.getByText("deeplink.importMcp")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "deeplink.import" }));

    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "deeplink.mcpImportSuccess",
        expect.objectContaining({ closeButton: true }),
      ),
    );
    expect(toastMock.warning).not.toHaveBeenCalled();
  });
});
