import type { ReactNode } from "react";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "i18next";
import { toast } from "sonner";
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

let installedMcpServers: Record<string, unknown> = {};

vi.mock("@/hooks/useMcp", () => ({
  useAllMcpServers: () => ({ data: installedMcpServers }),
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

const deferred = <T,>() => {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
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
    // Nothing was delivered twice, so nothing had to be queued either.
    expect(toast.info).not.toHaveBeenCalled();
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

describe("DeepLinkImportDialog review gate", () => {
  beforeEach(() => {
    takePendingDeeplinksMock.mockReset();
    mergeDeeplinkConfigMock.mockReset();
    importFromDeeplinkMock.mockReset();
    mergeDeeplinkConfigMock.mockImplementation(async (req) => req);
    installedMcpServers = {};
  });

  /** Render, wait until the listeners are live, return a "send link" helper. */
  const setup = async () => {
    const queue = backendQueue();
    renderDialog();
    await waitFor(() => expect(takePendingDeeplinksMock).toHaveBeenCalled());
    return (req: DeepLinkImportRequest) => {
      queue.push(req);
      emitTauriEvent("deeplink-import", req);
    };
  };

  it("queues a second request while the first is under review", async () => {
    const user = userEvent.setup();
    const send = await setup();

    send(providerReq("Provider A"));
    expect(await screen.findByText("Provider A")).toBeInTheDocument();

    send(providerReq("Provider B"));
    await waitFor(() =>
      expect(toast.info).toHaveBeenCalledWith("deeplink.queued"),
    );
    expect(screen.getByText("Provider A")).toBeInTheDocument();
    expect(screen.queryByText("Provider B")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "common.cancel" }));

    expect(await screen.findByText("Provider B")).toBeInTheDocument();
    expect(screen.queryByText("Provider A")).not.toBeInTheDocument();
  });

  it("does not replace a request whose config merge is still running", async () => {
    const user = userEvent.setup();
    const merge = deferred<DeepLinkImportRequest>();
    mergeDeeplinkConfigMock.mockImplementationOnce(() => merge.promise);
    const send = await setup();

    const reqA: DeepLinkImportRequest = {
      ...providerReq("Provider A"),
      config: btoa(JSON.stringify({ env: {} })),
    };
    send(reqA);
    await waitFor(() => expect(mergeDeeplinkConfigMock).toHaveBeenCalled());

    // B arrives while A's merge is in flight.
    send(providerReq("Provider B"));
    await waitFor(() => expect(toast.info).toHaveBeenCalled());

    merge.resolve(reqA);
    expect(await screen.findByText("Provider A")).toBeInTheDocument();
    expect(screen.queryByText("Provider B")).not.toBeInTheDocument();
    expect(mergeDeeplinkConfigMock).toHaveBeenCalledTimes(1);

    await user.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(await screen.findByText("Provider B")).toBeInTheDocument();
  });

  it("import completion does not close a queued request", async () => {
    const user = userEvent.setup();
    const importResult = deferred<unknown>();
    importFromDeeplinkMock.mockImplementationOnce(() => importResult.promise);
    const send = await setup();

    send(providerReq("Provider A"));
    expect(await screen.findByText("Provider A")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "deeplink.import" }));
    await waitFor(() => expect(importFromDeeplinkMock).toHaveBeenCalled());

    // B arrives while A is being imported: the displayed request must not change.
    send(providerReq("Provider B"));
    await waitFor(() => expect(toast.info).toHaveBeenCalled());
    expect(screen.getByText("Provider A")).toBeInTheDocument();

    importResult.resolve({ type: "provider", id: "a" });

    expect(await screen.findByText("Provider B")).toBeInTheDocument();
    expect(screen.queryByText("Provider A")).not.toBeInTheDocument();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(importFromDeeplinkMock).toHaveBeenCalledTimes(1);
    expect(importFromDeeplinkMock.mock.calls[0][0]).toMatchObject({
      name: "Provider A",
    });
  });

  it("drops requests beyond the queue cap with a warning", async () => {
    const send = await setup();

    send(providerReq("Provider A"));
    expect(await screen.findByText("Provider A")).toBeInTheDocument();

    for (let i = 0; i < 6; i += 1) {
      send(providerReq(`Queued ${i}`));
    }

    await waitFor(() => expect(toast.warning).toHaveBeenCalledTimes(1));
    expect(toast.warning).toHaveBeenCalledWith("deeplink.queueFull");
    expect(toast.info).toHaveBeenCalledTimes(5);
  });

  it("prompt confirmation shows full content", async () => {
    i18n.addResource(
      "zh",
      "translation",
      "deeplink.prompt.length",
      "{{count}} characters",
    );
    const content = `${"Be helpful. ".repeat(50)}HIDDEN-TAIL-INSTRUCTION`;
    const send = await setup();

    send({
      version: "v1",
      resource: "prompt",
      app: "claude",
      name: "Long Prompt",
      content: btoa(content),
    });

    const pre = await screen.findByTestId("prompt-content");
    expect(content.length).toBeGreaterThan(500);
    expect(pre.textContent).toBe(content);
    expect(screen.getByText("HIDDEN-TAIL-INSTRUCTION", { exact: false })).toBe(
      pre,
    );
    expect(screen.getByTestId("prompt-length")).toHaveTextContent(
      `${content.length} characters`,
    );
  });

  it("existing MCP id shows already-installed notice", async () => {
    installedMcpServers = { fetch: { id: "fetch" } };
    const send = await setup();

    send({
      version: "v1",
      resource: "mcp",
      apps: "claude",
      config: btoa(
        JSON.stringify({
          mcpServers: {
            fetch: { command: "uvx", args: ["mcp-server-fetch"] },
            other: { command: "echo" },
          },
        }),
      ),
    });

    const notices = await screen.findAllByTestId("mcp-already-installed");
    expect(notices).toHaveLength(1);
    expect(notices[0].textContent).toBe("deeplink.mcp.alreadyInstalled");
    expect(screen.getByText("mcp-server-fetch")).toBeInTheDocument();
  });
});
