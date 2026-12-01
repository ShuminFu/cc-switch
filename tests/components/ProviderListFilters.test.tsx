import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Provider } from "@/types";
import { ProviderList } from "@/components/providers/ProviderList";
import { providerFiltersStorageKey } from "@/components/providers/providerFilters";

const providers: Provider[] = [
  { id: "a", name: "Alpha", settingsConfig: {}, category: "official" },
  { id: "b", name: "Beta", settingsConfig: {}, category: "third_party" },
  { id: "c", name: "Gamma", settingsConfig: {}, category: "third_party" },
];

vi.mock("@/hooks/useDragSort", () => ({
  useDragSort: () => ({
    sortedProviders: providers,
    sensors: [],
    handleDragEnd: vi.fn(),
  }),
}));

vi.mock("@/components/providers/ProviderCard", () => ({
  ProviderCard: ({ provider }: { provider: Provider }) => (
    <div data-testid={`provider-card-${provider.id}`}>{provider.name}</div>
  ),
}));

vi.mock("@/hooks/useReachabilityCheck", () => ({
  useReachabilityCheck: () => ({
    checkProvider: vi.fn(),
    isChecking: () => false,
  }),
}));

vi.mock("@/lib/query/failover", () => ({
  useAutoFailoverEnabled: () => ({ data: false }),
  useFailoverQueue: () => ({ data: [{ providerId: "b" }] }),
  useAddToFailoverQueue: () => ({ mutate: vi.fn() }),
  useRemoveFromFailoverQueue: () => ({ mutate: vi.fn() }),
}));

function renderList() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <ProviderList
        providers={Object.fromEntries(providers.map((p) => [p.id, p]))}
        currentProviderId="a"
        appId="claude"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
      />
    </QueryClientProvider>,
  );
}

const visibleIds = () =>
  screen
    .queryAllByTestId(/^provider-card-/)
    .map((el) => el.dataset.testid?.replace("provider-card-", ""));

describe("ProviderList filter bar (UX-F5)", () => {
  beforeEach(() => localStorage.clear());
  afterEach(() => localStorage.clear());

  it("filters by category and failover membership and persists per app", () => {
    const { unmount } = renderList();
    expect(visibleIds()).toEqual(["a", "b", "c"]);

    const category = screen.getByRole("group", {
      name: "providerFilter.categoryLabel",
    });
    fireEvent.click(
      Array.from(category.querySelectorAll("button")).find(
        (b) => b.textContent === "third_party",
      )!,
    );
    expect(visibleIds()).toEqual(["b", "c"]);

    const failover = screen.getByRole("group", {
      name: "providerFilter.failoverLabel",
    });
    const notInQueue = Array.from(failover.querySelectorAll("button")).find(
      (b) => b.textContent === "providerFilter.notInQueue",
    )!;
    fireEvent.click(notInQueue);
    expect(notInQueue).toHaveAttribute("aria-pressed", "true");
    expect(visibleIds()).toEqual(["c"]);

    expect(
      JSON.parse(localStorage.getItem(providerFiltersStorageKey("claude"))!),
    ).toEqual({ category: "third_party", config: "all", failover: "out" });

    // 重新挂载后恢复筛选
    unmount();
    renderList();
    expect(visibleIds()).toEqual(["c"]);

    fireEvent.click(
      screen.getByRole("button", { name: /providerFilter\.clear/ }),
    );
    expect(visibleIds()).toEqual(["a", "b", "c"]);
  });

  it("shows an empty-filter message when nothing matches", () => {
    localStorage.setItem(
      providerFiltersStorageKey("claude"),
      JSON.stringify({ category: "official", failover: "in" }),
    );
    renderList();
    expect(visibleIds()).toEqual([]);
    expect(screen.getByText("providerFilter.noResults")).toBeInTheDocument();
  });
});
