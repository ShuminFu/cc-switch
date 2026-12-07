import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { server } from "../msw/server";
import { describe, it, expect, vi, beforeEach } from "vitest";
import type { ReactElement } from "react";
import type { Provider } from "@/types";
import type { AppId } from "@/lib/api";
import type { ProviderSpendStatus } from "@/types/usage";
import { ProviderList } from "@/components/providers/ProviderList";

const useDragSortMock = vi.fn();
const useSortableMock = vi.fn();
const providerCardRenderSpy = vi.fn();
const useProviderSpendOverviewMock = vi.hoisted(() => vi.fn());

vi.mock("@/lib/query/usage", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/query/usage")>()),
  useProviderSpendOverview: (...args: unknown[]) =>
    useProviderSpendOverviewMock(...args),
}));

// Hermes / OMO live-config lookups would hit commands without default MSW handlers.
vi.mock("@/hooks/useHermes", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/hooks/useHermes")>()),
  useHermesLiveProviderIds: () => ({ data: [] }),
  useHermesModelConfig: () => ({ data: undefined }),
}));

vi.mock("@/lib/query/omo", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/query/omo")>()),
  useCurrentOmoProviderId: () => ({ data: undefined }),
  useCurrentOmoSlimProviderId: () => ({ data: undefined }),
}));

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

vi.mock("@/lib/query/failover", () => ({
  useAutoFailoverEnabled: () => ({ data: false }),
  useFailoverQueue: () => ({ data: [] }),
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
  useProviderSpendOverviewMock.mockReset();
  useProviderSpendOverviewMock.mockReturnValue({ data: undefined });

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
      "Search name, notes, URL, or model...",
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

  describe("search", () => {
    const renderList = (
      providers: Provider[],
      appId: "claude" | "codex" | "openclaw" = "claude",
    ) => {
      useDragSortMock.mockReturnValue({
        sortedProviders: providers,
        sensors: [],
        handleDragEnd: vi.fn(),
      });

      renderWithQueryClient(
        <ProviderList
          providers={Object.fromEntries(providers.map((p) => [p.id, p]))}
          currentProviderId=""
          appId={appId}
          onSwitch={vi.fn()}
          onEdit={vi.fn()}
          onDelete={vi.fn()}
          onDuplicate={vi.fn()}
          onOpenWebsite={vi.fn()}
        />,
      );
    };

    const openSearch = () => {
      fireEvent.keyDown(window, { key: "f", metaKey: true });
      return screen.getByPlaceholderText(
        "Search name, notes, URL, or model...",
      ) as HTMLInputElement;
    };

    const lastSortableOptions = (id: string) =>
      useSortableMock.mock.calls
        .map(([options]) => options as { id: string; disabled?: boolean })
        .filter((options) => options.id === id)
        .at(-1);

    it("clears the filter when search is closed with Escape", () => {
      renderList([
        createProvider({ id: "alpha", name: "Alpha Labs" }),
        createProvider({ id: "beta", name: "Beta Works" }),
      ]);

      fireEvent.change(openSearch(), { target: { value: "beta" } });
      expect(
        screen.queryByTestId("provider-card-alpha"),
      ).not.toBeInTheDocument();

      fireEvent.keyDown(window, { key: "Escape" });

      expect(screen.getByTestId("provider-card-alpha")).toBeInTheDocument();
      expect(screen.getByTestId("provider-card-beta")).toBeInTheDocument();
      expect(openSearch().value).toBe("");
    });

    it("clears the filter when search is closed with the close button", () => {
      renderList([
        createProvider({ id: "alpha", name: "Alpha Labs" }),
        createProvider({ id: "beta", name: "Beta Works" }),
      ]);

      fireEvent.change(openSearch(), { target: { value: "gamma" } });
      expect(
        screen.getByText("No providers match your search."),
      ).toBeInTheDocument();

      fireEvent.click(
        screen.getByRole("button", { name: "Close provider search" }),
      );

      expect(screen.getByTestId("provider-card-alpha")).toBeInTheDocument();
      expect(screen.getByTestId("provider-card-beta")).toBeInTheDocument();
      expect(openSearch().value).toBe("");
    });

    it("disables drag sorting while a search term is active", () => {
      renderList([
        createProvider({ id: "alpha", name: "Alpha Labs" }),
        createProvider({ id: "beta", name: "Beta Works" }),
      ]);

      expect(lastSortableOptions("alpha")).toMatchObject({ disabled: false });
      expect(lastSortableOptions("beta")).toMatchObject({ disabled: false });

      fireEvent.change(openSearch(), { target: { value: "beta" } });

      expect(lastSortableOptions("beta")).toMatchObject({ disabled: true });
      expect(
        providerCardRenderSpy.mock.calls.at(-1)?.[0].dragHandleProps?.listeners,
      ).toBeUndefined();

      fireEvent.change(screen.getByDisplayValue("beta"), {
        target: { value: "  " },
      });

      expect(lastSortableOptions("alpha")).toMatchObject({ disabled: false });
      expect(lastSortableOptions("beta")).toMatchObject({ disabled: false });
    });

    it("matches a Claude provider by its ANTHROPIC_BASE_URL", () => {
      renderList([
        createProvider({
          id: "relay",
          name: "Relay",
          settingsConfig: {
            env: { ANTHROPIC_BASE_URL: "https://relay.example.com" },
          },
        }),
        createProvider({ id: "other", name: "Other" }),
      ]);

      fireEvent.change(openSearch(), { target: { value: "relay.example" } });

      expect(screen.getByTestId("provider-card-relay")).toBeInTheDocument();
      expect(
        screen.queryByTestId("provider-card-other"),
      ).not.toBeInTheDocument();
    });

    it("matches OpenClaw and Codex providers by their base URL", () => {
      renderList(
        [
          createProvider({
            id: "claw",
            name: "Claw",
            settingsConfig: { baseUrl: "https://claw-gateway.example.org/v1" },
          }),
          createProvider({
            id: "codex",
            name: "Codex Relay",
            settingsConfig: {
              config:
                'model_provider = "custom"\n[model_providers.custom]\nbase_url = "https://codex-host.example.net/v1"\n',
            },
          }),
        ],
        "openclaw",
      );

      const searchInput = openSearch();
      fireEvent.change(searchInput, { target: { value: "claw-gateway" } });
      expect(screen.getByTestId("provider-card-claw")).toBeInTheDocument();
      expect(
        screen.queryByTestId("provider-card-codex"),
      ).not.toBeInTheDocument();

      fireEvent.change(searchInput, { target: { value: "codex-host" } });
      expect(screen.getByTestId("provider-card-codex")).toBeInTheDocument();
      expect(
        screen.queryByTestId("provider-card-claw"),
      ).not.toBeInTheDocument();
    });

    it("matches a Claude provider by a configured model ID and shows the match count", () => {
      renderList([
        createProvider({
          id: "zhipu",
          name: "Zhipu Relay",
          settingsConfig: {
            env: { ANTHROPIC_DEFAULT_SONNET_MODEL: "GLM-4.6" },
          },
        }),
        createProvider({
          id: "kimi",
          name: "Kimi",
          settingsConfig: { env: { ANTHROPIC_MODEL: "kimi-k2" } },
        }),
        createProvider({ id: "plain", name: "Plain" }),
      ]);

      const searchInput = openSearch();
      expect(screen.queryByText(/ of 3$/)).not.toBeInTheDocument();

      fireEvent.change(searchInput, { target: { value: "glm-4.6" } });

      expect(screen.getByTestId("provider-card-zhipu")).toBeInTheDocument();
      expect(
        screen.queryByTestId("provider-card-kimi"),
      ).not.toBeInTheDocument();
      expect(
        screen.queryByTestId("provider-card-plain"),
      ).not.toBeInTheDocument();
      expect(screen.getByText("1 of 3")).toBeInTheDocument();

      fireEvent.change(searchInput, { target: { value: "-" } });
      expect(screen.getByText("2 of 3")).toBeInTheDocument();

      fireEvent.change(searchInput, { target: { value: "" } });
      expect(screen.queryByText(/ of 3$/)).not.toBeInTheDocument();
      expect(screen.getByTestId("provider-card-plain")).toBeInTheDocument();
    });

    it("keeps the match-count live region mounted while the search is open", () => {
      renderList([
        createProvider({
          id: "zhipu",
          name: "Zhipu Relay",
          settingsConfig: {
            env: { ANTHROPIC_DEFAULT_SONNET_MODEL: "GLM-4.6" },
          },
        }),
        createProvider({ id: "plain", name: "Plain" }),
      ]);

      const searchInput = openSearch();
      // dnd-kit renders its own status region, so find ours via the input.
      const countRegion = () =>
        document.getElementById(
          searchInput.getAttribute("aria-describedby") ?? "",
        );
      const liveRegion = countRegion();
      expect(liveRegion).not.toBeNull();
      expect(liveRegion).toHaveAttribute("role", "status");
      expect(liveRegion).toHaveAttribute("aria-live", "polite");
      expect(liveRegion).toHaveTextContent("");

      fireEvent.change(searchInput, { target: { value: "glm-4.6" } });
      expect(countRegion()).toBe(liveRegion);
      expect(liveRegion).toHaveTextContent("1 of 2");

      fireEvent.click(screen.getByRole("button", { name: "Clear" }));
      expect(liveRegion).toBeInTheDocument();
      expect(countRegion()).toBe(liveRegion);
      expect(liveRegion).toHaveTextContent("");
    });

    it("matches a Codex provider by the model in its TOML config", () => {
      renderList(
        [
          createProvider({
            id: "codex-glm",
            name: "Codex GLM",
            settingsConfig: {
              config:
                'model_provider = "custom"\nmodel = "glm-4.6"\n[model_providers.custom]\nbase_url = "https://glm.example.com/v1"\n',
            },
          }),
          createProvider({
            id: "codex-gpt",
            name: "Codex GPT",
            settingsConfig: { config: 'model = "gpt-5.5"\n' },
          }),
        ],
        "codex",
      );

      fireEvent.change(openSearch(), { target: { value: "GLM-4.6" } });

      expect(screen.getByTestId("provider-card-codex-glm")).toBeInTheDocument();
      expect(
        screen.queryByTestId("provider-card-codex-gpt"),
      ).not.toBeInTheDocument();
      expect(screen.getByText("1 of 2")).toBeInTheDocument();
    });

    it("matches an OpenClaw provider by a model id in its catalog", () => {
      renderList(
        [
          createProvider({
            id: "claw-glm",
            name: "Claw GLM",
            settingsConfig: {
              baseUrl: "https://claw.example.com/v1",
              models: [{ id: "GLM-4.6", name: "GLM" }],
            },
          }),
          createProvider({
            id: "claw-kimi",
            name: "Claw Kimi",
            settingsConfig: { models: [{ id: "kimi-k2" }] },
          }),
        ],
        "openclaw",
      );

      fireEvent.change(openSearch(), { target: { value: "glm-4.6" } });

      expect(screen.getByTestId("provider-card-claw-glm")).toBeInTheDocument();
      expect(
        screen.queryByTestId("provider-card-claw-kimi"),
      ).not.toBeInTheDocument();
      expect(screen.getByText("1 of 2")).toBeInTheDocument();
    });
  });

  describe("spend overview", () => {
    const providers = ["a", "b", "c"].map((id) =>
      createProvider({ id, name: id.toUpperCase() }),
    );

    const spendFor = (providerId: string): ProviderSpendStatus => ({
      providerId,
      todayUsd: "0.500000",
      monthUsd: "3.000000",
      todayRequests: 2,
      lastUsedAt: 1_773_576_000,
      dailyLimitUsd: null,
      monthlyLimitUsd: null,
      dailyExceeded: false,
      monthlyExceeded: false,
    });

    const renderList = (appId: AppId) => {
      useDragSortMock.mockReturnValue({
        sortedProviders: providers,
        sensors: [],
        handleDragEnd: vi.fn(),
      });
      renderWithQueryClient(
        <ProviderList
          providers={Object.fromEntries(providers.map((p) => [p.id, p]))}
          currentProviderId="a"
          appId={appId}
          onSwitch={vi.fn()}
          onEdit={vi.fn()}
          onDelete={vi.fn()}
          onDuplicate={vi.fn()}
          onOpenWebsite={vi.fn()}
        />,
      );
    };

    const lastSpendProp = (id: string) =>
      providerCardRenderSpy.mock.calls
        .filter(([props]) => props.provider.id === id)
        .at(-1)?.[0].spend;

    it("queries once per list render and hands each card only its own spend", () => {
      useProviderSpendOverviewMock.mockReturnValue({
        data: [spendFor("a"), spendFor("c"), spendFor("deleted")],
      });

      renderList("codex");

      expect(useProviderSpendOverviewMock).toHaveBeenCalledWith("codex", {
        enabled: true,
      });
      expect(
        useProviderSpendOverviewMock.mock.calls.every(
          ([appId]) => appId === "codex",
        ),
      ).toBe(true);
      // Every list render renders all three cards but queries the overview once.
      expect(providerCardRenderSpy.mock.calls.length).toBe(
        3 * useProviderSpendOverviewMock.mock.calls.length,
      );
      expect(lastSpendProp("a")).toEqual(spendFor("a"));
      expect(lastSpendProp("b")).toBeUndefined();
      expect(lastSpendProp("c")).toEqual(spendFor("c"));
    });

    it.each<AppId>([
      "claude",
      "claude-desktop",
      "codex",
      "gemini",
      "grokbuild",
    ])("enables the overview for %s", async (appId) => {
      let desktopStatusRequests = 0;
      server.use(
        http.post("http://tauri.local/get_claude_desktop_status", () => {
          desktopStatusRequests += 1;
          return HttpResponse.json({ supported: true });
        }),
      );

      renderList(appId);

      expect(useProviderSpendOverviewMock).toHaveBeenCalledWith(appId, {
        enabled: true,
      });
      if (appId === "claude-desktop") {
        // Let the status query settle before its handler is reset.
        await waitFor(() => expect(desktopStatusRequests).toBe(1));
      }
    });

    it.each<AppId>(["opencode", "openclaw", "hermes"])(
      "does not query or show spend for %s",
      (appId) => {
        useProviderSpendOverviewMock.mockReturnValue({
          data: [spendFor("a")],
        });

        renderList(appId);

        expect(useProviderSpendOverviewMock).toHaveBeenCalledWith(appId, {
          enabled: false,
        });
        expect(
          useProviderSpendOverviewMock.mock.calls.some(
            ([, options]) => options.enabled,
          ),
        ).toBe(false);
        expect(lastSpendProp("a")).toBeUndefined();
      },
    );
  });
});
