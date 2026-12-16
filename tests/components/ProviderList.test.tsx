import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, it, expect, vi, beforeEach } from "vitest";
import type { ReactElement } from "react";
import { http, HttpResponse } from "msw";
import type { Provider } from "@/types";
import { ProviderList } from "@/components/providers/ProviderList";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import userEvent from "@testing-library/user-event";
import { server } from "../msw/server";

const TAURI_ENDPOINT = "http://tauri.local";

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
  autoEnabled: false,
  queue: [] as Array<{ providerId: string }>,
  health: new Map<string, unknown>(),
  healthCalls: [] as unknown[][],
}));

vi.mock("@/lib/query/failover", () => ({
  useAutoFailoverEnabled: () => ({ data: failoverState.autoEnabled }),
  useFailoverQueue: () => ({ data: failoverState.queue }),
  useProvidersHealth: (...args: unknown[]) => {
    failoverState.healthCalls.push(args);
    return failoverState.health;
  },
  useAddToFailoverQueue: () => ({ mutate: vi.fn() }),
  useRemoveFromFailoverQueue: () => ({ mutate: vi.fn() }),
  useReorderFailoverQueue: () => ({ mutate: vi.fn() }),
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
  useDragSortMock.mockReset();
  useSortableMock.mockReset();
  providerCardRenderSpy.mockClear();
  failoverState.autoEnabled = false;
  failoverState.queue = [];
  failoverState.health = new Map();
  failoverState.healthCalls = [];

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
      name: "Add Provider",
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

  it("does not re-render cards when the parent passes new callback identities (PERF-20)", () => {
    const providerA = createProvider({ id: "a", name: "A" });
    const providerB = createProvider({ id: "b", name: "B" });
    const providers = { a: providerA, b: providerB };
    useDragSortMock.mockReturnValue({
      sortedProviders: [providerA, providerB],
      sensors: [],
      handleDragEnd: vi.fn(),
    });
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const latestSwitch = vi.fn();
    const renderList = (onSwitch: (p: Provider) => void) => (
      <QueryClientProvider client={queryClient}>
        <ProviderList
          providers={providers}
          currentProviderId="a"
          appId="claude"
          onSwitch={onSwitch}
          onEdit={() => undefined}
          onDelete={() => undefined}
          onDuplicate={() => undefined}
          onOpenWebsite={() => undefined}
        />
      </QueryClientProvider>
    );

    const { rerender } = render(renderList(() => undefined));
    expect(providerCardRenderSpy).toHaveBeenCalledTimes(2);

    // Simulates a proxy-status poll re-rendering the page with fresh inline
    // handlers: the memoised cards must not re-render.
    rerender(renderList(latestSwitch));
    expect(providerCardRenderSpy).toHaveBeenCalledTimes(2);

    // The stable handler still calls the latest prop.
    fireEvent.click(screen.getByTestId("switch-a"));
    expect(latestSwitch).toHaveBeenCalledWith(providerA);
  });

  it("passes the in-flight mutation state to every card (FE-PROV-49)", () => {
    const providerA = createProvider({ id: "a", name: "A" });
    const providerB = createProvider({ id: "b", name: "B" });
    useDragSortMock.mockReturnValue({
      sortedProviders: [providerA, providerB],
      sensors: [],
      handleDragEnd: vi.fn(),
    });

    renderWithQueryClient(
      <ProviderList
        providers={{ a: providerA, b: providerB }}
        currentProviderId="a"
        appId="claude"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
        isActionPending
      />,
    );

    expect(providerCardRenderSpy).toHaveBeenCalledTimes(2);
    for (const call of providerCardRenderSpy.mock.calls) {
      expect(call[0].isActionPending).toBe(true);
    }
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
      "Search name, notes, or URL...",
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
    expect(
      screen.getByText("No providers match your search."),
    ).toBeInTheDocument();
  });

  it("does not manufacture a Pi selection summary card", async () => {
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_pi_current_state`, () =>
        HttpResponse.json({
          enabledProviderIds: [],
        }),
      ),
    );

    renderWithQueryClient(
      <ProviderList
        providers={{}}
        currentProviderId=""
        appId="pi"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
        onCreate={vi.fn()}
      />,
    );

    expect(
      await screen.findByText("No API key providers yet"),
    ).toBeInTheDocument();
    expect(providerCardRenderSpy).not.toHaveBeenCalled();
    expect(
      screen.queryByRole("button", { name: "Add Provider" }),
    ).not.toBeInTheDocument();
  });

  it("does not expose proxy or failover actions on Pi provider cards", async () => {
    const currentProvider = createProvider({
      id: "current-pi",
      name: "Current Pi",
    });
    const inactiveProvider = createProvider({
      id: "inactive-pi",
      name: "Inactive Pi",
    });
    useDragSortMock.mockReturnValue({
      sortedProviders: [currentProvider, inactiveProvider],
      sensors: [],
      handleDragEnd: vi.fn(),
    });
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_pi_current_state`, () =>
        HttpResponse.json({
          enabledProviderIds: ["current-pi", "inactive-pi"],
        }),
      ),
    );

    renderWithQueryClient(
      <ProviderList
        providers={{
          [currentProvider.id]: currentProvider,
          [inactiveProvider.id]: inactiveProvider,
        }}
        currentProviderId="current-pi"
        appId="pi"
        isProxyRunning
        isProxyTakeover
        activeProviderId="current-pi"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
      />,
    );

    await waitFor(() => {
      const currentCards = providerCardRenderSpy.mock.calls
        .map(([props]) => props)
        .filter((props) => props.provider.id === "current-pi");
      const inactiveCards = providerCardRenderSpy.mock.calls
        .map(([props]) => props)
        .filter((props) => props.provider.id === "inactive-pi");
      expect(currentCards).not.toHaveLength(0);
      expect(inactiveCards).not.toHaveLength(0);
      expect(currentCards.at(-1)).toMatchObject({
        isCurrent: false,
        isRemovalProtected: false,
        isProxyRunning: false,
        isProxyTakeover: false,
        isAutoFailoverEnabled: false,
        activeProviderId: undefined,
        onToggleFailover: undefined,
      });
      expect(inactiveCards.at(-1)).toMatchObject({
        isCurrent: false,
        isProxyRunning: false,
        isProxyTakeover: false,
      });
      expect(currentCards.at(-1)).not.toHaveProperty("piCurrentRoute");
    });
  });

  it("derives Pi membership only from the native provider ID list", async () => {
    const provider = createProvider({
      id: "drifted-pi",
      name: "Saved Pi",
      settingsConfig: { models: [{ id: "saved-model" }] },
    });
    useDragSortMock.mockReturnValue({
      sortedProviders: [provider],
      sensors: [],
      handleDragEnd: vi.fn(),
    });
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_pi_current_state`, () =>
        HttpResponse.json({
          enabledProviderIds: ["drifted-pi"],
        }),
      ),
    );

    renderWithQueryClient(
      <ProviderList
        providers={{ [provider.id]: provider }}
        currentProviderId=""
        appId="pi"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
      />,
    );

    await waitFor(() => {
      const latestCardProps = providerCardRenderSpy.mock.calls
        .map(([props]) => props)
        .filter((props) => props.provider.id === provider.id)
        .at(-1);
      expect(latestCardProps).toMatchObject({
        isCurrent: false,
        isInConfig: true,
        isRemovalProtected: false,
        isStateChangeProtected: false,
      });
    });
  });

  it("sets an inactive Pi provider through the ordinary provider action", async () => {
    const provider = createProvider({
      id: "inactive-pi",
      name: "Inactive Pi",
      settingsConfig: {
        models: [
          { id: "model-a", name: "Model A" },
          { id: "model-b", name: "Model B" },
        ],
      },
    });
    const onSwitch = vi.fn();
    useDragSortMock.mockReturnValue({
      sortedProviders: [provider],
      sensors: [],
      handleDragEnd: vi.fn(),
    });
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_pi_current_state`, () =>
        HttpResponse.json({
          enabledProviderIds: ["other-pi"],
        }),
      ),
    );

    renderWithQueryClient(
      <ProviderList
        providers={{ [provider.id]: provider }}
        currentProviderId=""
        appId="pi"
        onSwitch={onSwitch}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
      />,
    );

    fireEvent.click(await screen.findByTestId("switch-inactive-pi"));
    expect(onSwitch).toHaveBeenCalledWith(provider);
    const latestCardProps = providerCardRenderSpy.mock.calls
      .map(([props]) => props)
      .filter((props) => props.provider.id === "inactive-pi")
      .at(-1);
    expect(latestCardProps).not.toHaveProperty("onSwitchPiModel");
  });

  it("does not use legacy metadata when Pi's authoritative state is unavailable", async () => {
    const provider = createProvider({
      id: "legacy-pi",
      name: "Legacy Pi",
      meta: { liveConfigManaged: true },
    });
    useDragSortMock.mockReturnValue({
      sortedProviders: [provider],
      sensors: [],
      handleDragEnd: vi.fn(),
    });
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_pi_current_state`, () =>
        HttpResponse.json("current state unavailable", { status: 500 }),
      ),
    );

    renderWithQueryClient(
      <ProviderList
        providers={{ [provider.id]: provider }}
        currentProviderId=""
        appId="pi"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
      />,
    );

    await screen.findByRole("alert");
    await waitFor(() => {
      const latestCardProps = providerCardRenderSpy.mock.calls
        .map(([props]) => props)
        .filter((props) => props.provider.id === provider.id)
        .at(-1);
      expect(latestCardProps).toMatchObject({
        isCurrent: false,
        isInConfig: false,
        isStateChangeProtected: true,
      });
    });
  });

  it("keeps Pi provider creation on the page-level add action", async () => {
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_pi_current_state`, () =>
        HttpResponse.json({
          enabledProviderIds: [],
        }),
      ),
    );

    renderWithQueryClient(
      <ProviderList
        providers={{}}
        currentProviderId=""
        appId="pi"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
        onCreate={vi.fn()}
      />,
    );

    await screen.findByText("No API key providers yet");
    expect(
      screen.queryByRole("button", { name: "Import Current Config" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Add Provider" }),
    ).not.toBeInTheDocument();
  });

  it("matches providers by configured model and endpoint (FE-PROV-54)", () => {
    const withModel = createProvider({
      id: "m",
      name: "Relay One",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://one.example.com",
          ANTHROPIC_MODEL: "glm-5.1",
        },
      },
    });
    const other = createProvider({ id: "o", name: "Relay Two" });
    useDragSortMock.mockReturnValue({
      sortedProviders: [withModel, other],
      sensors: [],
      handleDragEnd: vi.fn(),
    });

    renderWithQueryClient(
      <ProviderList
        providers={{ m: withModel, o: other }}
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
      "Search name, notes, or URL...",
    );
    fireEvent.change(searchInput, { target: { value: "glm-5" } });
    expect(screen.getByTestId("provider-card-m")).toBeInTheDocument();
    expect(screen.queryByTestId("provider-card-o")).not.toBeInTheDocument();
    fireEvent.change(searchInput, { target: { value: "one.example" } });
    expect(screen.getByTestId("provider-card-m")).toBeInTheDocument();
  });

  it("polls health once for the queued providers and hands each card its entry (FE-ARCH-09)", () => {
    const a = createProvider({ id: "a", name: "A" });
    const b = createProvider({ id: "b", name: "B" });
    const healthA = { provider_id: "a", is_healthy: false };
    failoverState.autoEnabled = true;
    failoverState.queue = [{ providerId: "a" }];
    failoverState.health = new Map([["a", healthA]]);
    useDragSortMock.mockReturnValue({
      sortedProviders: [a, b],
      sensors: [],
      handleDragEnd: vi.fn(),
    });

    renderWithQueryClient(
      <ProviderList
        providers={{ a, b }}
        currentProviderId="a"
        appId="claude"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
        isProxyRunning
        isProxyTakeover
      />,
    );

    expect(failoverState.healthCalls.at(-1)).toEqual(["claude", ["a"], true]);
    const lastProps = (id: string) =>
      providerCardRenderSpy.mock.calls
        .map(([props]) => props)
        .filter((props) => props.provider.id === id)
        .at(-1);
    expect(lastProps("a").health).toBe(healthA);
    expect(lastProps("b").health).toBeUndefined();
  });

  it("virtualises long lists so only part of the cards mount (FE-ARCH-09)", () => {
    // jsdom has no layout: give the scroll container a viewport-sized box.
    const heightSpy = vi
      .spyOn(HTMLElement.prototype, "offsetHeight", "get")
      .mockReturnValue(800);
    const widthSpy = vi
      .spyOn(HTMLElement.prototype, "offsetWidth", "get")
      .mockReturnValue(800);
    const many = Array.from({ length: 120 }, (_, i) =>
      createProvider({ id: `p${i}`, name: `Provider ${i}` }),
    );
    useDragSortMock.mockReturnValue({
      sortedProviders: many,
      sensors: [],
      handleDragEnd: vi.fn(),
    });

    renderWithQueryClient(
      <ProviderList
        providers={Object.fromEntries(many.map((p) => [p.id, p]))}
        currentProviderId="p0"
        appId="claude"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
      />,
    );

    expect(screen.getByTestId("provider-list-virtual")).toBeInTheDocument();
    expect(screen.getByTestId("provider-card-p0")).toBeInTheDocument();
    const mounted = screen.queryAllByTestId(/^provider-card-/).length;
    expect(mounted).toBeGreaterThan(0);
    expect(mounted).toBeLessThan(many.length);
    expect(screen.queryByTestId("provider-card-p119")).not.toBeInTheDocument();
    heightSpy.mockRestore();
    widthSpy.mockRestore();
  });

  it("lets keyboard-only users reach the 60th card of a virtualised list (CCS-091, P7-09)", async () => {
    const heightSpy = vi
      .spyOn(HTMLElement.prototype, "offsetHeight", "get")
      .mockReturnValue(800);
    const widthSpy = vi
      .spyOn(HTMLElement.prototype, "offsetWidth", "get")
      .mockReturnValue(800);
    const many = Array.from({ length: 60 }, (_, i) =>
      createProvider({ id: `p${i}`, name: `Provider ${i}` }),
    );
    useDragSortMock.mockReturnValue({
      sortedProviders: many,
      sensors: [],
      handleDragEnd: vi.fn(),
    });

    renderWithQueryClient(
      <ProviderList
        providers={Object.fromEntries(many.map((p) => [p.id, p]))}
        currentProviderId="p0"
        appId="claude"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
      />,
    );
    expect(screen.getByTestId("provider-list-virtual")).toBeInTheDocument();
    expect(screen.queryByTestId("provider-card-p59")).not.toBeInTheDocument();

    const user = userEvent.setup();
    screen.getByTestId("switch-p0").focus();
    for (let i = 0; i < 600; i += 1) {
      if (
        screen
          .queryByTestId("provider-card-p59")
          ?.contains(document.activeElement)
      )
        break;
      await user.tab();
    }
    expect(
      screen.getByTestId("provider-card-p59").contains(document.activeElement),
    ).toBe(true);
    // The focused card stays mounted, so focus is never dropped to <body>.
    expect(document.activeElement).not.toBe(document.body);
    heightSpy.mockRestore();
    widthSpy.mockRestore();
  });

  it("ignores Ctrl+F while a full-screen panel is open (CCS-091)", async () => {
    const provider = createProvider({ id: "alpha", name: "Alpha Labs" });
    useDragSortMock.mockReturnValue({
      sortedProviders: [provider],
      sensors: [],
      handleDragEnd: vi.fn(),
    });

    const list = (
      <ProviderList
        providers={{ alpha: provider }}
        currentProviderId=""
        appId="claude"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
      />
    );
    const { unmount } = renderWithQueryClient(
      <>
        {list}
        <FullScreenPanel isOpen title="Add provider" onClose={vi.fn()}>
          <p>form</p>
        </FullScreenPanel>
      </>,
    );

    fireEvent.keyDown(window, { key: "f", ctrlKey: true });
    expect(
      screen.queryByPlaceholderText("Search name, notes, or URL..."),
    ).not.toBeInTheDocument();
    unmount();

    // Without a panel the shortcut still opens the search.
    renderWithQueryClient(list);
    fireEvent.keyDown(window, { key: "f", ctrlKey: true });
    expect(
      screen.getByPlaceholderText("Search name, notes, or URL..."),
    ).toBeInTheDocument();
  });

  it("filters by category and failover-queue chips (FE-PROV-33)", () => {
    const providers = [
      createProvider({ id: "o1", name: "Off", category: "official" }),
      ...Array.from({ length: 5 }, (_, i) =>
        createProvider({
          id: `a${i}`,
          name: `Agg ${i}`,
          category: "aggregator",
        }),
      ),
    ];
    failoverState.autoEnabled = true;
    failoverState.queue = [{ providerId: "a1" }];
    useDragSortMock.mockReturnValue({
      sortedProviders: providers,
      sensors: [],
      handleDragEnd: vi.fn(),
    });

    renderWithQueryClient(
      <ProviderList
        providers={Object.fromEntries(providers.map((p) => [p.id, p]))}
        currentProviderId="o1"
        appId="claude"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
        isProxyTakeover
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "Official" }));
    expect(screen.getByTestId("provider-card-o1")).toBeInTheDocument();
    expect(screen.queryByTestId("provider-card-a0")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "All" }));
    fireEvent.click(screen.getByRole("button", { name: "In failover queue" }));
    expect(screen.getByTestId("provider-card-a1")).toBeInTheDocument();
    expect(screen.queryByTestId("provider-card-o1")).not.toBeInTheDocument();
    expect(screen.queryAllByTestId(/^provider-card-/)).toHaveLength(1);
  });

  it("moves the focused card with Alt+Up / Alt+Down as a keyboard alternative to dragging (PRODUCT-28)", () => {
    const a = createProvider({ id: "a", name: "A", sortIndex: 0 });
    const b = createProvider({ id: "b", name: "B", sortIndex: 1 });
    const reorder = vi.fn(async () => {});
    useDragSortMock.mockReturnValue({
      sortedProviders: [a, b],
      sensors: [],
      handleDragEnd: vi.fn(),
      reorder,
    });

    renderWithQueryClient(
      <ProviderList
        providers={{ a, b }}
        currentProviderId="a"
        appId="claude"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
      />,
    );

    const editB = screen.getByTestId("edit-b");
    fireEvent.keyDown(editB, { key: "ArrowUp", altKey: true });
    expect(reorder).toHaveBeenCalledWith("b", "a");

    // Without Alt, or past the end of the list, nothing moves.
    fireEvent.keyDown(editB, { key: "ArrowUp" });
    fireEvent.keyDown(editB, { key: "ArrowDown", altKey: true });
    expect(reorder).toHaveBeenCalledTimes(1);
  });
});
