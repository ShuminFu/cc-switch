import { act, fireEvent, render, screen } from "@testing-library/react";
import { QueryClientProvider, type QueryClient } from "@tanstack/react-query";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  vi,
  type MockInstance,
} from "vitest";
import type { Provider } from "@/types";
import { providersApi } from "@/lib/api/providers";
import { providerKeys } from "@/lib/query/keys";
import { useProvidersQuery } from "@/lib/query/queries";
import { ProviderList } from "@/components/providers/ProviderList";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("@/components/providers/ProviderCard", () => ({
  ProviderCard: ({
    provider,
    isCurrent,
  }: {
    provider: Provider;
    isCurrent: boolean;
  }) => (
    <div data-testid={`provider-card-${provider.id}`}>
      {isCurrent ? "current" : "inactive"}
    </div>
  ),
}));

vi.mock("@/hooks/useStreamCheck", () => ({
  useStreamCheck: () => ({ checkProvider: vi.fn(), isChecking: () => false }),
}));

vi.mock("@/lib/query/failover", () => ({
  useAutoFailoverEnabled: () => ({ data: false }),
  useFailoverQueue: () => ({ data: [] }),
  useAddToFailoverQueue: () => ({ mutate: vi.fn() }),
  useRemoveFromFailoverQueue: () => ({ mutate: vi.fn() }),
}));

const provider = (id: string): Provider => ({
  id,
  name: `Provider ${id}`,
  settingsConfig: {},
  sortIndex: id.charCodeAt(0),
});

/** Wires useProvidersQuery into ProviderList the same way App/ProvidersView do. */
function ProvidersHarness() {
  const { data, isLoading, isError, error, isFetching, refetch } =
    useProvidersQuery("claude");
  return (
    <ProviderList
      providers={data?.providers ?? {}}
      currentProviderId={data?.currentProviderId ?? ""}
      appId="claude"
      isLoading={isLoading}
      loadError={isError ? error : null}
      onRetryLoad={() => void refetch()}
      isRetryingLoad={isFetching}
      onSwitch={vi.fn()}
      onEdit={vi.fn()}
      onDelete={vi.fn()}
      onDuplicate={vi.fn()}
      onOpenWebsite={vi.fn()}
      onCreate={vi.fn()}
    />
  );
}

const renderHarness = (client: QueryClient) =>
  render(
    <QueryClientProvider client={client}>
      <ProvidersHarness />
    </QueryClientProvider>,
  );

const refetchProviders = (client: QueryClient) =>
  act(async () => {
    await client.refetchQueries({ queryKey: providerKeys.list("claude") });
  });

describe("provider list load errors (CCS-264)", () => {
  let getAll: MockInstance<typeof providersApi.getAll>;
  let getCurrent: MockInstance<typeof providersApi.getCurrent>;

  beforeEach(() => {
    getAll = vi.spyOn(providersApi, "getAll");
    getCurrent = vi.spyOn(providersApi, "getCurrent");
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("keeps the last list and shows Retry when a later get_providers rejects", async () => {
    getAll.mockResolvedValueOnce({ a: provider("a") });
    getCurrent.mockResolvedValue("a");
    const client = createTestQueryClient();
    renderHarness(client);

    expect(await screen.findByTestId("provider-card-a")).toHaveTextContent(
      "current",
    );

    getAll.mockRejectedValueOnce("database is locked");
    await refetchProviders(client);

    const banner = await screen.findByTestId("provider-load-error");
    expect(banner).toHaveTextContent("provider.refreshFailed");
    expect(banner).toHaveTextContent("database is locked");
    expect(screen.getByTestId("provider-card-a")).toHaveTextContent("current");
    expect(
      screen.queryByText("provider.importCurrent"),
    ).not.toBeInTheDocument();

    getAll.mockResolvedValueOnce({ a: provider("a"), b: provider("b") });
    fireEvent.click(screen.getByRole("button", { name: "common.retry" }));

    expect(await screen.findByTestId("provider-card-b")).toBeInTheDocument();
    expect(screen.queryByTestId("provider-load-error")).not.toBeInTheDocument();
  });

  it("shows an error state, not the empty/import state, when the first load rejects", async () => {
    getAll.mockRejectedValueOnce("database is locked");
    getCurrent.mockResolvedValue("a");
    const client = createTestQueryClient();
    renderHarness(client);

    const banner = await screen.findByTestId("provider-load-error");
    expect(banner).toHaveTextContent("provider.loadFailed");
    expect(banner).toHaveTextContent("database is locked");
    expect(screen.queryByText("provider.noProviders")).not.toBeInTheDocument();
    expect(
      screen.queryByText("provider.importCurrent"),
    ).not.toBeInTheDocument();

    getAll.mockResolvedValueOnce({ a: provider("a") });
    fireEvent.click(screen.getByRole("button", { name: "common.retry" }));

    expect(await screen.findByTestId("provider-card-a")).toHaveTextContent(
      "current",
    );
    expect(screen.queryByTestId("provider-load-error")).not.toBeInTheDocument();
  });

  it("keeps the previous current id when only get_current_provider rejects", async () => {
    getAll.mockResolvedValueOnce({ a: provider("a") });
    getCurrent.mockResolvedValueOnce("a");
    const client = createTestQueryClient();
    renderHarness(client);

    expect(await screen.findByTestId("provider-card-a")).toHaveTextContent(
      "current",
    );

    getAll.mockResolvedValueOnce({ a: provider("a"), b: provider("b") });
    getCurrent.mockRejectedValueOnce("database is locked");
    vi.spyOn(console, "error").mockImplementation(() => {});
    await refetchProviders(client);

    // The refreshed list is shown and the current marker is not cleared.
    expect(await screen.findByTestId("provider-card-b")).toHaveTextContent(
      "inactive",
    );
    expect(screen.getByTestId("provider-card-a")).toHaveTextContent("current");
    expect(screen.queryByTestId("provider-load-error")).not.toBeInTheDocument();
  });
});
