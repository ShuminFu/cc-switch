/**
 * Batch actions on the provider list (CCS-1320): selection mode, delete
 * with one confirmation, batched endpoint test and "Add to team bundle".
 */
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Provider } from "@/types";
import { ProviderList } from "@/components/providers/ProviderList";
import { TeamBundlesSection } from "@/components/settings/TeamBundlesSection";
import { requestBundleSelection } from "@/lib/bundleSelectionRequest";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";
import { useEnLocale } from "../utils/enLocale";

const TAURI = "http://tauri.local";

vi.mock("@/components/providers/ProviderCard", () => ({
  ProviderCard: ({ provider }: { provider: Provider }) => (
    <div data-testid={`provider-card-${provider.id}`}>{provider.name}</div>
  ),
}));
vi.mock("@/hooks/useStreamCheck", () => ({
  useStreamCheck: () => ({ checkProvider: vi.fn(), isChecking: () => false }),
}));

const provider = (id: string, baseUrl?: string): Provider => ({
  id,
  name: `Relay ${id}`,
  settingsConfig: baseUrl ? { env: { ANTHROPIC_BASE_URL: baseUrl } } : {},
  sortIndex: Number(id.replace(/\D/g, "")),
});

const PROVIDERS: Record<string, Provider> = {
  p1: provider("p1", "https://one.example"),
  p2: provider("p2", "https://two.example"),
  p3: provider("p3"),
  p4: provider("p4", "https://four.example"),
};

function renderList(onAddToBundle = vi.fn()) {
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderList
        providers={PROVIDERS}
        currentProviderId="p4"
        appId="claude"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
        onAddToBundle={onAddToBundle}
      />
    </QueryClientProvider>,
  );
  return onAddToBundle;
}

async function selectThree() {
  fireEvent.click(screen.getByRole("button", { name: "Select" }));
  await screen.findByTestId("provider-batch-bar");
  for (const id of ["p1", "p2", "p3"]) {
    fireEvent.click(
      screen.getByRole("checkbox", { name: `Select Relay ${id}` }),
    );
  }
  expect(screen.getByText("3 of 4 selected")).toBeInTheDocument();
}

describe("provider batch actions (CCS-1320)", () => {
  useEnLocale([
    "provider.selectMode",
    "provider.selectProvider",
    "providerBatch.selected",
    "providerBatch.delete",
    "providerBatch.deleteTitle",
    "providerBatch.test",
    "providerBatch.addToBundle",
    "providerBatch.latency",
    "providerBatch.noEndpoint",
    "providerBatch.unreachable",
    "common.confirm",
  ]);

  beforeEach(() => {
    if (!Element.prototype.scrollIntoView) {
      Element.prototype.scrollIntoView = () => {};
    }
  });

  it("asks once and deletes the three selected providers", async () => {
    const deleted: string[] = [];
    server.use(
      http.post(`${TAURI}/delete_provider`, async ({ request }) => {
        deleted.push(((await request.json()) as { id: string }).id);
        return HttpResponse.json(true);
      }),
    );
    renderList();
    await selectThree();
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    expect(await screen.findByText("Delete 3 providers?")).toBeInTheDocument();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    expect(deleted).toEqual([]);
    const confirm = screen
      .getAllByRole("button")
      .filter((b) => /Delete|Confirm/.test(b.textContent ?? ""))
      .at(-1)!;
    fireEvent.click(confirm);
    await waitFor(() => expect(deleted).toEqual(["p1", "p2", "p3"]));
  });

  it("tests the selected endpoints in one call", async () => {
    let urls: string[] = [];
    server.use(
      http.post(`${TAURI}/test_api_endpoints`, async ({ request }) => {
        urls = ((await request.json()) as { urls: string[] }).urls;
        return HttpResponse.json([
          { url: "https://one.example", latency: 120, status: 200 },
          { url: "https://two.example", latency: null, error: "timeout" },
        ]);
      }),
    );
    renderList();
    await selectThree();
    fireEvent.click(screen.getByRole("button", { name: "Test endpoints" }));
    const results = await screen.findByTestId("provider-batch-results");
    expect(urls).toEqual(["https://one.example", "https://two.example"]);
    expect(results).toHaveTextContent("Relay p1120 ms");
    expect(results).toHaveTextContent("Relay p2unreachable");
    expect(results).toHaveTextContent("Relay p3no endpoint");
  });

  it("opens Team bundles with the selected providers checked", async () => {
    const onAddToBundle = renderList();
    await selectThree();
    fireEvent.click(screen.getByRole("button", { name: "Add to team bundle" }));
    expect(onAddToBundle).toHaveBeenCalledTimes(1);
    // Selection mode ends once the request is handed over.
    expect(screen.queryByTestId("provider-batch-bar")).toBeNull();
  });

  it("pre-fills the bundle export from the request", async () => {
    server.use(
      http.post(`${TAURI}/get_bundle_signing_key`, () =>
        HttpResponse.json({ keyId: "KEY1", publicKey: "pk" }),
      ),
      http.post(`${TAURI}/get_providers`, () => HttpResponse.json(PROVIDERS)),
    );
    requestBundleSelection("claude", ["p1", "p2", "p3"]);
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <TeamBundlesSection />
      </QueryClientProvider>,
    );
    const checkbox = (name: string) =>
      screen
        .getByText(name)
        .closest("label")!
        .querySelector('[role="checkbox"]')!;
    await screen.findByText("Relay p4");
    expect(checkbox("Relay p1").getAttribute("aria-checked")).toBe("true");
    expect(checkbox("Relay p2").getAttribute("aria-checked")).toBe("true");
    expect(checkbox("Relay p3").getAttribute("aria-checked")).toBe("true");
    expect(checkbox("Relay p4").getAttribute("aria-checked")).toBe("false");
  });
});
