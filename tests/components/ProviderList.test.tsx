import {
  render,
  screen,
  fireEvent,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, it, expect, vi, beforeEach } from "vitest";
import type { ReactElement } from "react";
import type { Provider } from "@/types";
import { ProviderList } from "@/components/providers/ProviderList";

const useDragSortMock = vi.fn();
const useSortableMock = vi.fn();
const providerCardRenderSpy = vi.fn();

vi.mock("@/hooks/useDragSort", () => ({
  useDragSort: (...args: unknown[]) => useDragSortMock(...args),
}));

vi.mock("@/components/providers/ProviderCard", () => ({
  ProviderCard: (props: any) => {
    providerCardRenderSpy(props);
    const {
      provider,
      onSwitch,
      onEdit,
      onDelete,
      onDuplicate,
      onConfigureUsage,
    } = props;

    return (
      <div data-testid={`provider-card-${provider.id}`}>
        <button
          data-testid={`switch-${provider.id}`}
          onClick={() => onSwitch(provider)}
        >
          switch
        </button>
        <button
          data-testid={`edit-${provider.id}`}
          onClick={() => onEdit(provider)}
        >
          edit
        </button>
        <button
          data-testid={`duplicate-${provider.id}`}
          onClick={() => onDuplicate(provider)}
        >
          duplicate
        </button>
        <button
          data-testid={`usage-${provider.id}`}
          onClick={() => onConfigureUsage(provider)}
        >
          usage
        </button>
        <button
          data-testid={`delete-${provider.id}`}
          onClick={() => onDelete(provider)}
        >
          delete
        </button>
        <span data-testid={`is-current-${provider.id}`}>
          {props.isCurrent ? "current" : "inactive"}
        </span>
        <span data-testid={`drag-attr-${provider.id}`}>
          {props.dragHandleProps?.attributes?.["data-dnd-id"] ?? "none"}
        </span>
      </div>
    );
  },
}));

vi.mock("@/components/UsageFooter", () => ({
  default: () => <div data-testid="usage-footer" />,
}));

vi.mock("@dnd-kit/sortable", async () => {
  const actual = await vi.importActual<any>("@dnd-kit/sortable");

  return {
    ...actual,
    useSortable: (...args: unknown[]) => useSortableMock(...args),
  };
});

// Mock hooks that use QueryClient
vi.mock("@/hooks/useStreamCheck", () => ({
  useStreamCheck: () => ({
    checkProvider: vi.fn(),
    isChecking: () => false,
  }),
}));

const failoverState = vi.hoisted(() => ({
  enabled: false,
  queue: [] as Array<{ providerId: string }>,
  add: vi.fn(),
  remove: vi.fn(),
}));

vi.mock("@/lib/query/failover", () => ({
  useAutoFailoverEnabled: () => ({ data: failoverState.enabled }),
  useFailoverQueue: () => ({ data: failoverState.queue }),
  useAddToFailoverQueue: () => ({
    mutate: vi.fn(),
    mutateAsync: failoverState.add,
  }),
  useRemoveFromFailoverQueue: () => ({
    mutate: vi.fn(),
    mutateAsync: failoverState.remove,
  }),
  useReorderFailoverQueue: () => ({ mutate: vi.fn() }),
  useAppProvidersHealth: () => ({ data: undefined }),
}));

function createProvider(overrides: Partial<Provider> = {}): Provider {
  return {
    id: overrides.id ?? "provider-1",
    name: overrides.name ?? "Test Provider",
    settingsConfig: overrides.settingsConfig ?? {},
    category: overrides.category,
    createdAt: overrides.createdAt,
    sortIndex: overrides.sortIndex,
    meta: overrides.meta,
    websiteUrl: overrides.websiteUrl,
  };
}

function renderWithQueryClient(ui: ReactElement) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });

  return render(
    <QueryClientProvider client={queryClient}>{ui}</QueryClientProvider>,
  );
}

beforeEach(() => {
  failoverState.enabled = false;
  failoverState.queue = [];
  failoverState.add.mockReset().mockResolvedValue(undefined);
  failoverState.remove.mockReset().mockResolvedValue(undefined);
  useDragSortMock.mockReset();
  useSortableMock.mockReset();
  providerCardRenderSpy.mockClear();

  useSortableMock.mockImplementation(({ id }: { id: string }) => ({
    setNodeRef: vi.fn(),
    attributes: { "data-dnd-id": id },
    listeners: { onPointerDown: vi.fn() },
    transform: null,
    transition: null,
    isDragging: false,
  }));

  useDragSortMock.mockReturnValue({
    sortedProviders: [],
    sensors: [],
    handleDragEnd: vi.fn(),
  });
});

describe("ProviderList Component", () => {
  it("should render skeleton placeholders when loading", () => {
    const { container } = renderWithQueryClient(
      <ProviderList
        providers={{}}
        currentProviderId=""
        appId="claude"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
        isLoading
      />,
    );

    const placeholders = container.querySelectorAll(
      ".border-dashed.border-muted-foreground\\/40",
    );
    expect(placeholders).toHaveLength(3);
  });

  it("should show empty state and trigger create callback when no providers exist", () => {
    const handleCreate = vi.fn();
    useDragSortMock.mockReturnValueOnce({
      sortedProviders: [],
      sensors: [],
      handleDragEnd: vi.fn(),
    });

    renderWithQueryClient(
      <ProviderList
        providers={{}}
        currentProviderId=""
        appId="claude"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
        onCreate={handleCreate}
      />,
    );

    const addButton = screen.getByRole("button", {
      name: "provider.addProvider",
    });
    fireEvent.click(addButton);

    expect(handleCreate).toHaveBeenCalledTimes(1);
  });

  it("should render in order returned by useDragSort and pass through action callbacks", () => {
    const providerA = createProvider({ id: "a", name: "A" });
    const providerB = createProvider({ id: "b", name: "B" });

    const handleSwitch = vi.fn();
    const handleEdit = vi.fn();
    const handleDelete = vi.fn();
    const handleDuplicate = vi.fn();
    const handleUsage = vi.fn();
    const handleOpenWebsite = vi.fn();

    useDragSortMock.mockReturnValue({
      sortedProviders: [providerB, providerA],
      sensors: [],
      handleDragEnd: vi.fn(),
    });

    renderWithQueryClient(
      <ProviderList
        providers={{ a: providerA, b: providerB }}
        currentProviderId="b"
        appId="claude"
        onSwitch={handleSwitch}
        onEdit={handleEdit}
        onDelete={handleDelete}
        onDuplicate={handleDuplicate}
        onConfigureUsage={handleUsage}
        onOpenWebsite={handleOpenWebsite}
      />,
    );

    // Verify sort order
    expect(providerCardRenderSpy).toHaveBeenCalledTimes(2);
    expect(providerCardRenderSpy.mock.calls[0][0].provider.id).toBe("b");
    expect(providerCardRenderSpy.mock.calls[1][0].provider.id).toBe("a");

    // Verify current provider marker
    expect(providerCardRenderSpy.mock.calls[0][0].isCurrent).toBe(true);

    // Drag attributes from useSortable
    expect(
      providerCardRenderSpy.mock.calls[0][0].dragHandleProps?.attributes[
        "data-dnd-id"
      ],
    ).toBe("b");
    expect(
      providerCardRenderSpy.mock.calls[1][0].dragHandleProps?.attributes[
        "data-dnd-id"
      ],
    ).toBe("a");

    // Trigger action buttons
    fireEvent.click(screen.getByTestId("switch-b"));
    fireEvent.click(screen.getByTestId("edit-b"));
    fireEvent.click(screen.getByTestId("duplicate-b"));
    fireEvent.click(screen.getByTestId("usage-b"));
    fireEvent.click(screen.getByTestId("delete-a"));

    expect(handleSwitch).toHaveBeenCalledWith(providerB);
    expect(handleEdit).toHaveBeenCalledWith(providerB);
    expect(handleDuplicate).toHaveBeenCalledWith(providerB);
    expect(handleUsage).toHaveBeenCalledWith(providerB);
    expect(handleDelete).toHaveBeenCalledWith(providerA);

    // Verify useDragSort call parameters
    expect(useDragSortMock).toHaveBeenCalledWith(
      { a: providerA, b: providerB },
      "claude",
    );
  });

  it("filters providers with the search input", () => {
    const providerAlpha = createProvider({ id: "alpha", name: "Alpha Labs" });
    const providerBeta = createProvider({ id: "beta", name: "Beta Works" });

    useDragSortMock.mockReturnValue({
      sortedProviders: [providerAlpha, providerBeta],
      sensors: [],
      handleDragEnd: vi.fn(),
    });

    renderWithQueryClient(
      <ProviderList
        providers={{ alpha: providerAlpha, beta: providerBeta }}
        currentProviderId=""
        appId="claude"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
      />,
    );

    fireEvent.keyDown(window, { key: "f", metaKey: true });
    const searchInput = screen.getByPlaceholderText(
      "provider.searchPlaceholder",
    );
    // Initially both providers are rendered
    expect(screen.getByTestId("provider-card-alpha")).toBeInTheDocument();
    expect(screen.getByTestId("provider-card-beta")).toBeInTheDocument();

    fireEvent.change(searchInput, { target: { value: "beta" } });
    expect(screen.queryByTestId("provider-card-alpha")).not.toBeInTheDocument();
    expect(screen.getByTestId("provider-card-beta")).toBeInTheDocument();

    fireEvent.change(searchInput, { target: { value: "gamma" } });
    expect(screen.queryByTestId("provider-card-alpha")).not.toBeInTheDocument();
    expect(screen.queryByTestId("provider-card-beta")).not.toBeInTheDocument();
    expect(screen.getByText("provider.noSearchResults")).toBeInTheDocument();
  });

  it("search matches base URL and model, and Ctrl/Cmd+F focuses it (UX-07)", () => {
    const relay = createProvider({
      id: "relay",
      name: "Relay",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://relay.example.com/anthropic",
          ANTHROPIC_MODEL: "deepseek-v4-pro",
        },
      },
    });
    const codex = createProvider({
      id: "codex",
      name: "Codexish",
      settingsConfig: {
        config: 'model = "gpt-5-codex"\nbase_url = "https://gw.internal/v1"\n',
      },
    });
    useDragSortMock.mockReturnValue({
      sortedProviders: [relay, codex],
      sensors: [],
      handleDragEnd: vi.fn(),
    });
    renderWithQueryClient(
      <ProviderList
        providers={{ relay, codex }}
        currentProviderId=""
        appId="claude"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
      />,
    );

    // the shared ListToolbar search is always visible
    const input = screen.getByRole("searchbox", {
      name: "provider.searchAriaLabel",
    });
    fireEvent.keyDown(window, { key: "f", ctrlKey: true });
    expect(input).toHaveFocus();

    fireEvent.change(input, { target: { value: "relay.example" } });
    expect(screen.getByTestId("provider-card-relay")).toBeInTheDocument();
    expect(screen.queryByTestId("provider-card-codex")).not.toBeInTheDocument();

    fireEvent.change(input, { target: { value: "deepseek" } });
    expect(screen.getByTestId("provider-card-relay")).toBeInTheDocument();

    fireEvent.change(input, { target: { value: "gpt-5-codex" } });
    expect(screen.getByTestId("provider-card-codex")).toBeInTheDocument();
    expect(screen.queryByTestId("provider-card-relay")).not.toBeInTheDocument();

    fireEvent.change(input, { target: { value: "gw.internal" } });
    expect(screen.getByTestId("provider-card-codex")).toBeInTheDocument();
  });

  describe("bulk actions (UX-07)", () => {
    const a = createProvider({ id: "a", name: "Alpha" });
    const b = createProvider({ id: "b", name: "Beta" });
    const c = createProvider({ id: "c", name: "Gamma" });

    function renderList(
      extra: Partial<Parameters<typeof ProviderList>[0]> = {},
    ) {
      useDragSortMock.mockReturnValue({
        sortedProviders: [a, b, c],
        sensors: [],
        handleDragEnd: vi.fn(),
      });
      return renderWithQueryClient(
        <ProviderList
          providers={{ a, b, c }}
          currentProviderId="a"
          appId="claude"
          onSwitch={vi.fn()}
          onEdit={vi.fn()}
          onDelete={vi.fn()}
          onDuplicate={vi.fn()}
          onOpenWebsite={vi.fn()}
          {...extra}
        />,
      );
    }

    const bulkGroup = () =>
      screen.getByRole("group", { name: "list.bulkActions" });

    it("selects rows and all rows through the shared toolbar", () => {
      renderList({ onBulkDelete: vi.fn() });
      expect(screen.queryByRole("group", { name: "list.bulkActions" })).toBe(
        null,
      );
      fireEvent.click(
        screen.getAllByRole("checkbox", { name: "list.selectItem" })[1],
      );
      expect(bulkGroup()).toBeInTheDocument();
      expect(screen.getByText("list.selectedCount")).toBeInTheDocument();

      fireEvent.click(screen.getByRole("checkbox", { name: "list.selectAll" }));
      const rows = screen.getAllByRole("checkbox", { name: "list.selectItem" });
      expect(rows).toHaveLength(3);
      rows.forEach((row) => expect(row).toBeChecked());

      fireEvent.click(
        screen.getByRole("button", { name: "list.clearSelection" }),
      );
      rows.forEach((row) => expect(row).not.toBeChecked());
    });

    it("bulk delete confirms, skips the current provider and uses the undoable flow", async () => {
      const onBulkDelete = vi.fn();
      renderList({ onBulkDelete });
      fireEvent.click(screen.getByRole("checkbox", { name: "list.selectAll" }));
      fireEvent.click(
        within(bulkGroup()).getByRole("button", {
          name: "list.deleteSelected",
        }),
      );
      // the confirmation mentions the skipped (current) provider
      const dialog = await screen.findByRole("dialog");
      expect(dialog).toHaveTextContent("provider.bulk.deleteSkipped");
      expect(onBulkDelete).not.toHaveBeenCalled();
      fireEvent.click(within(dialog).getByRole("button", { name: /confirm/ }));
      await waitFor(() => expect(onBulkDelete).toHaveBeenCalledTimes(1));
      expect(onBulkDelete.mock.calls[0][0].map((p: Provider) => p.id)).toEqual([
        "b",
        "c",
      ]);
    });

    it("cannot bulk-delete when only the current provider is selected", () => {
      const onBulkDelete = vi.fn();
      renderList({ onBulkDelete });
      const [first] = screen.getAllByRole("checkbox", {
        name: "list.selectItem",
      });
      fireEvent.click(first);
      expect(
        within(bulkGroup()).getByRole("button", {
          name: "list.deleteSelected",
        }),
      ).toBeDisabled();
    });

    it("also guards the provider the proxy routes to", async () => {
      const onBulkDelete = vi.fn();
      renderList({ onBulkDelete, activeProviderId: "c" });
      fireEvent.click(screen.getByRole("checkbox", { name: "list.selectAll" }));
      fireEvent.click(
        within(bulkGroup()).getByRole("button", {
          name: "list.deleteSelected",
        }),
      );
      const dialog = await screen.findByRole("dialog");
      fireEvent.click(within(dialog).getByRole("button", { name: /confirm/ }));
      await waitFor(() => expect(onBulkDelete).toHaveBeenCalledTimes(1));
      expect(onBulkDelete.mock.calls[0][0].map((p: Provider) => p.id)).toEqual([
        "b",
      ]);
    });

    it("adds to and removes from the failover queue in failover mode", async () => {
      failoverState.enabled = true;
      failoverState.queue = [{ providerId: "b" }];
      renderList({ isProxyTakeover: true, isProxyRunning: true });
      // no bulk delete without the handler
      fireEvent.click(screen.getByRole("checkbox", { name: "list.selectAll" }));
      expect(
        within(bulkGroup()).queryByRole("button", {
          name: "list.deleteSelected",
        }),
      ).toBe(null);

      fireEvent.click(
        within(bulkGroup()).getByRole("button", {
          name: "provider.bulk.addToFailover",
        }),
      );
      await waitFor(() => expect(failoverState.add).toHaveBeenCalledTimes(2));
      expect(failoverState.add.mock.calls.map(([v]) => v)).toEqual([
        { appType: "claude", providerId: "a" },
        { appType: "claude", providerId: "c" },
      ]);
      // selection is cleared after the action
      await waitFor(() =>
        expect(screen.queryByRole("group", { name: "list.bulkActions" })).toBe(
          null,
        ),
      );

      fireEvent.click(screen.getByRole("checkbox", { name: "list.selectAll" }));
      fireEvent.click(
        within(bulkGroup()).getByRole("button", {
          name: "provider.bulk.removeFromFailover",
        }),
      );
      await waitFor(() =>
        expect(failoverState.remove).toHaveBeenCalledWith({
          appType: "claude",
          providerId: "b",
        }),
      );
      expect(failoverState.remove).toHaveBeenCalledTimes(1);
    });

    it("hides failover bulk actions outside failover mode", () => {
      renderList({ onBulkDelete: vi.fn() });
      fireEvent.click(screen.getByRole("checkbox", { name: "list.selectAll" }));
      expect(
        within(bulkGroup()).queryByRole("button", {
          name: "provider.bulk.addToFailover",
        }),
      ).toBe(null);
    });
  });
});
