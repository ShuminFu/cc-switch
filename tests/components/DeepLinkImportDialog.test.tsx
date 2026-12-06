import type { ReactNode } from "react";
import { render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { DeepLinkImportDialog } from "@/components/DeepLinkImportDialog";
import type { DeepLinkImportRequest } from "@/lib/api/deeplink";
import { emitTauriEvent } from "../msw/tauriMocks";

const takePendingDeeplinksMock =
  vi.fn<() => Promise<DeepLinkImportRequest[]>>();
const mergeDeeplinkConfigMock =
  vi.fn<(req: DeepLinkImportRequest) => Promise<DeepLinkImportRequest>>();
const importFromDeeplinkMock = vi.fn();

vi.mock("@/lib/api/deeplink", () => ({
  deeplinkApi: {
    takePendingDeeplinks: () => takePendingDeeplinksMock(),
    mergeDeeplinkConfig: (req: DeepLinkImportRequest) =>
      mergeDeeplinkConfigMock(req),
    importFromDeeplink: (req: DeepLinkImportRequest) =>
      importFromDeeplinkMock(req),
  },
}));

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

const providerReq = (name: string): DeepLinkImportRequest => ({
  version: "v1",
  resource: "provider",
  app: "claude",
  name,
  homepage: "https://example.com",
  endpoint: "https://api.example.com",
  apiKey: "sk-test-1234567890",
});

const renderDialog = () => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  return render(<DeepLinkImportDialog />, { wrapper });
};

/** Queue semantics of the backend: a drain returns everything once. */
const backendQueue = (initial: DeepLinkImportRequest[] = []) => {
  let queue = [...initial];
  takePendingDeeplinksMock.mockImplementation(async () => {
    const drained = queue;
    queue = [];
    return drained;
  });
  return {
    push: (req: DeepLinkImportRequest) => {
      queue.push(req);
    },
  };
};

describe("DeepLinkImportDialog pending queue", () => {
  beforeEach(() => {
    takePendingDeeplinksMock.mockReset();
    mergeDeeplinkConfigMock.mockReset();
    importFromDeeplinkMock.mockReset();
    mergeDeeplinkConfigMock.mockImplementation(async (req) => ({
      ...req,
      notes: "merged",
    }));
  });

  it("opens a request queued before mount", async () => {
    backendQueue([providerReq("Queued Provider")]);

    renderDialog();

    expect(await screen.findByText("Queued Provider")).toBeInTheDocument();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    expect(takePendingDeeplinksMock).toHaveBeenCalled();
  });

  it("event and mount drain do not double-open", async () => {
    const req: DeepLinkImportRequest = {
      ...providerReq("Once Provider"),
      config: btoa(JSON.stringify({ env: {} })),
      configFormat: "json",
    };
    backendQueue([req]);

    renderDialog();
    expect(await screen.findByText("Once Provider")).toBeInTheDocument();

    // The same request is announced by the event, but the queue is empty now.
    emitTauriEvent("deeplink-import", req);

    await waitFor(() =>
      expect(takePendingDeeplinksMock.mock.calls.length).toBeGreaterThanOrEqual(
        2,
      ),
    );
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    expect(screen.getAllByText("Once Provider")).toHaveLength(1);
    expect(mergeDeeplinkConfigMock).toHaveBeenCalledTimes(1);
  });

  it("ignores the event payload and pulls the request from the backend", async () => {
    const queue = backendQueue();

    renderDialog();
    await waitFor(() => expect(takePendingDeeplinksMock).toHaveBeenCalled());
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    queue.push(providerReq("From Queue"));
    emitTauriEvent("deeplink-import", providerReq("From Payload"));

    expect(await screen.findByText("From Queue")).toBeInTheDocument();
    expect(screen.queryByText("From Payload")).not.toBeInTheDocument();
  });
});
