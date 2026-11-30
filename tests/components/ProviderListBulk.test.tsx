import { describe, expect, it, vi, beforeEach } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import type { Provider } from "@/types";
import { ProviderList } from "@/components/providers/ProviderList";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";
import { expectNoSeriousA11yViolations } from "../utils/axe";

const toastSuccess = vi.fn();
vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: vi.fn(),
    warning: vi.fn(),
    info: vi.fn(),
  }),
}));

const providers: Provider[] = [
  { id: "a", name: "Alpha", settingsConfig: {}, meta: { tags: ["work"] } },
  { id: "b", name: "Beta", settingsConfig: {}, meta: { tags: ["home"] } },
  { id: "c", name: "Gamma", settingsConfig: {}, meta: { tags: ["Work"] } },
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
    <div data-testid={`card-${provider.id}`}>{provider.name}</div>
  ),
}));
vi.mock("@/hooks/useStreamCheck", () => ({
  useStreamCheck: () => ({ checkProvider: vi.fn(), isChecking: () => false }),
}));

function renderList() {
  const client = createTestQueryClient();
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
        reviewBeforeSwitch={false}
        onReviewBeforeSwitchChange={vi.fn()}
      />
    </QueryClientProvider>,
  );
}

describe("UX-05 bulk provider actions", () => {
  beforeEach(() => toastSuccess.mockReset());

  it("bulk delete moves the selection to the trash and undoes it as one action", async () => {
    const deleted: string[][] = [];
    const restored: string[][] = [];
    server.use(
      http.post(
        "http://tauri.local/delete_providers_bulk",
        async ({ request }) => {
          const { ids } = (await request.json()) as { ids: string[] };
          deleted.push(ids);
          return HttpResponse.json({
            deleted: ids,
            trashIds: ids.map((id) => `t-${id}`),
            failed: [],
          });
        },
      ),
      http.post(
        "http://tauri.local/restore_trash_items",
        async ({ request }) => {
          const { ids } = (await request.json()) as { ids: string[] };
          restored.push(ids);
          return HttpResponse.json([]);
        },
      ),
    );
    renderList();

    fireEvent.click(screen.getByRole("button", { name: /ux\.bulk\.select$/ }));
    expect(screen.getByRole("toolbar")).toBeInTheDocument();
    // Select all, then deselect Gamma by its checkbox.
    fireEvent.click(screen.getByRole("button", { name: "ux.bulk.selectAll" }));
    const boxes = screen.getAllByRole("checkbox");
    fireEvent.click(boxes[2]);
    await expectNoSeriousA11yViolations();

    fireEvent.click(screen.getByRole("button", { name: /ux\.bulk\.delete$/ }));
    fireEvent.click(
      await screen.findByRole("button", { name: "common.confirm" }),
    );

    await waitFor(() => expect(deleted).toEqual([["a", "b"]]));
    await waitFor(() => expect(toastSuccess).toHaveBeenCalled());
    const [, options] = toastSuccess.mock.calls[0] as [
      string,
      { action: { onClick: () => Promise<void> } },
    ];
    await options.action.onClick();
    // One undo restores the whole batch with a single call.
    expect(restored).toEqual([["t-a", "t-b"]]);
  });

  it("filters by tag (case-insensitive) and tags the selection", async () => {
    const tagged: unknown[] = [];
    server.use(
      http.post(
        "http://tauri.local/update_provider_tags",
        async ({ request }) => {
          tagged.push(await request.json());
          return HttpResponse.json([]);
        },
      ),
    );
    renderList();
    const filter = screen.getByRole("group", { name: "ux.tags.filterLabel" });
    const workChip = Array.from(filter.querySelectorAll("button")).find(
      (b) => b.textContent === "#work",
    )!;
    fireEvent.click(workChip);
    expect(workChip).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByTestId("card-a")).toBeInTheDocument();
    expect(screen.getByTestId("card-c")).toBeInTheDocument();
    expect(screen.queryByTestId("card-b")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: /ux\.bulk\.select$/ }));
    fireEvent.click(screen.getByRole("button", { name: "ux.bulk.selectAll" }));
    fireEvent.change(
      screen.getByRole("textbox", { name: "ux.tags.inputLabel" }),
      {
        target: { value: "#fast, eu" },
      },
    );
    fireEvent.click(screen.getByRole("button", { name: /ux\.tags\.add/ }));
    await waitFor(() =>
      expect(tagged).toEqual([
        { app: "claude", ids: ["a", "c"], add: ["fast", "eu"], remove: [] },
      ]),
    );
  });
});
