import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Provider } from "@/types";
import { ProviderList } from "@/components/providers/ProviderList";

const providers: Provider[] = [
  { id: "a", name: "Alpha", settingsConfig: {} },
  { id: "b", name: "Beta", settingsConfig: {} },
  { id: "c", name: "Gamma", settingsConfig: {} },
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
  useFailoverQueue: () => ({ data: [] }),
  useAddToFailoverQueue: () => ({ mutate: vi.fn() }),
  useRemoveFromFailoverQueue: () => ({ mutate: vi.fn() }),
}));

const bulk = {
  pending: null,
  deleteMany: vi.fn().mockResolvedValue(undefined),
  addToFailover: vi.fn().mockResolvedValue(undefined),
  removeFromFailover: vi.fn().mockResolvedValue(undefined),
  addToConfig: vi.fn().mockResolvedValue(undefined),
  removeFromConfig: vi.fn().mockResolvedValue(undefined),
  exportMany: vi.fn().mockResolvedValue(undefined),
};
vi.mock("@/components/providers/useBulkProviderActions", () => ({
  useBulkProviderActions: () => bulk,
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

describe("ProviderList bulk operations (UX-F4)", () => {
  beforeEach(() => localStorage.clear());

  it("selects providers and confirms before deleting, keeping the current one", async () => {
    renderList();
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();

    const toggle = screen.getByRole("button", { name: /providerBulk\.select/ });
    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute("aria-pressed", "true");
    expect(
      screen.getByRole("toolbar", { name: "providerBulk.toolbarLabel" }),
    ).toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", { name: "providerBulk.selectAll" }),
    );
    expect(screen.getAllByRole("checkbox")).toHaveLength(3);
    screen
      .getAllByRole("checkbox")
      .forEach((box) => expect(box).toHaveAttribute("data-state", "checked"));

    fireEvent.click(
      screen.getByRole("button", { name: /providerBulk\.delete/ }),
    );
    // 当前供应商（a）不会被删除
    expect(
      await screen.findByText(/providerBulk\.skippedCurrent/),
    ).toBeInTheDocument();
    expect(bulk.deleteMany).not.toHaveBeenCalled();

    const dialog = screen.getByRole("dialog");
    fireEvent.click(
      Array.from(dialog.querySelectorAll("button")).find(
        (btn) => btn.textContent === "providerBulk.delete",
      )!,
    );
    await waitFor(() =>
      expect(bulk.deleteMany).toHaveBeenCalledWith([
        providers[1],
        providers[2],
      ]),
    );
  });

  it("runs non-destructive actions on the selection directly", () => {
    renderList();
    fireEvent.click(
      screen.getByRole("button", { name: /providerBulk\.select/ }),
    );
    fireEvent.click(
      screen.getAllByRole("checkbox", {
        name: "providerBulk.selectProvider",
      })[0],
    );

    fireEvent.click(
      screen.getByRole("button", { name: /providerBulk\.addToFailover/ }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: /providerBulk\.export/ }),
    );
    expect(bulk.addToFailover).toHaveBeenCalledWith([providers[0]]);
    expect(bulk.exportMany).toHaveBeenCalledWith([providers[0]]);
    // Claude 不是累加模式应用：没有「加入/移出配置」
    expect(
      screen.queryByRole("button", { name: /providerBulk\.removeFromConfig/ }),
    ).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "providerBulk.exit" }));
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
  });
});
