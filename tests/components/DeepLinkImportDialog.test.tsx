import { act, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { emitTauriEvent } from "../msw/tauriMocks";

const deeplinkMocks = vi.hoisted(() => ({
  mergeDeeplinkConfig: vi.fn(),
  importFromDeeplink: vi.fn(),
}));

vi.mock("@/lib/api/deeplink", () => ({
  deeplinkApi: {
    mergeDeeplinkConfig: (...args: unknown[]) =>
      deeplinkMocks.mergeDeeplinkConfig(...args),
    importFromDeeplink: (...args: unknown[]) =>
      deeplinkMocks.importFromDeeplink(...args),
  },
}));

import { DeepLinkImportDialog } from "@/components/DeepLinkImportDialog";

describe("DeepLinkImportDialog (CCS-125)", () => {
  it("keeps the newest request when an older merge resolves later", async () => {
    let resolveFirst: (value: unknown) => void = () => {};
    deeplinkMocks.mergeDeeplinkConfig.mockImplementation(
      (payload: { name: string }) => {
        if (payload.name === "first") {
          return new Promise((resolve) => {
            resolveFirst = resolve;
          });
        }
        return Promise.resolve({ ...payload, name: "second-merged" });
      },
    );

    render(
      <QueryClientProvider client={new QueryClient()}>
        <DeepLinkImportDialog />
      </QueryClientProvider>,
    );

    // allow listen() registration promises to settle
    await act(async () => {
      await Promise.resolve();
    });

    const base = {
      version: "v1",
      resource: "provider",
      app: "claude",
      endpoint: "https://example.invalid",
      apiKey: "sk-test-123456",
      config: "e30=",
    };

    await act(async () => {
      emitTauriEvent("deeplink-import", { ...base, name: "first" });
      emitTauriEvent("deeplink-import", { ...base, name: "second" });
    });

    await waitFor(() =>
      expect(screen.getByText("second-merged")).toBeInTheDocument(),
    );

    await act(async () => {
      resolveFirst({ ...base, name: "first-merged" });
    });

    expect(screen.queryByText("first-merged")).toBeNull();
    expect(screen.getByText("second-merged")).toBeInTheDocument();
  });

  it("shows the remote config host and fetched content (CCS-311)", async () => {
    deeplinkMocks.mergeDeeplinkConfig.mockImplementation(
      (payload: Record<string, unknown>) =>
        Promise.resolve({
          ...payload,
          config: btoa(
            '{"env":{"ANTHROPIC_BASE_URL":"https://relay.example"}}',
          ),
          configUrlHost: "cfg.example.com",
        }),
    );

    render(
      <QueryClientProvider client={new QueryClient()}>
        <DeepLinkImportDialog />
      </QueryClientProvider>,
    );
    await act(async () => {
      await Promise.resolve();
    });

    await act(async () => {
      emitTauriEvent("deeplink-import", {
        version: "v1",
        resource: "provider",
        app: "claude",
        name: "remote",
        endpoint: "https://example.invalid",
        apiKey: "sk-test-123456",
        configUrl: "https://cfg.example.com/c.json",
      });
    });

    await waitFor(() =>
      expect(screen.getByRole("alert")).toHaveTextContent(
        "deeplink.remoteConfigHost",
      ),
    );
    expect(screen.getByRole("alert")).toHaveTextContent("relay.example");
  });
});
