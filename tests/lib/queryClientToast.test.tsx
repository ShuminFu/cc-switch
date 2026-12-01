// UX-01, end to end: with the app's query client and the real Toaster, a
// polling storm of failing refetches across several loaded views shows ONE
// error toast (de-duplicated by id) while the views keep their last data.
import { QueryClientProvider, useQuery } from "@tanstack/react-query";
import { act, render, screen, waitFor } from "@testing-library/react";
import { toast } from "sonner";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { Toaster } from "@/components/ui/sonner";
import { ThemeProvider } from "@/components/theme-provider";
import { createAppQueryClient } from "@/lib/query/queryClient";

beforeAll(() => {
  window.matchMedia ??= ((query: string) => ({
    matches: false,
    media: query,
    onchange: null,
    addListener: () => {},
    removeListener: () => {},
    addEventListener: () => {},
    removeEventListener: () => {},
    dispatchEvent: () => false,
  })) as typeof window.matchMedia;
});

afterEach(() => {
  act(() => {
    toast.dismiss();
  });
});

const backend = { down: false };

function View({ name, silent = false }: { name: string; silent?: boolean }) {
  const { data } = useQuery({
    queryKey: ["view", name],
    queryFn: () =>
      backend.down
        ? Promise.reject(new Error("backend down"))
        : Promise.resolve(`${name} data`),
    retry: false,
    meta: silent ? { silentBackgroundError: true } : undefined,
  });
  return <p>{data ?? `${name} loading`}</p>;
}

function renderApp() {
  const client = createAppQueryClient();
  render(
    <ThemeProvider defaultTheme="light" storageKey="query-toast-test-theme">
      <QueryClientProvider client={client}>
        <View name="providers" />
        <View name="usage" />
        <View name="health" silent />
      </QueryClientProvider>
      <Toaster />
    </ThemeProvider>,
  );
  return client;
}

describe("global background-error toast, rendered (UX-01)", () => {
  it("several failing refetches show one toast; views keep their data", async () => {
    backend.down = false;
    const client = renderApp();
    expect(await screen.findByText("providers data")).toBeInTheDocument();
    expect(await screen.findByText("usage data")).toBeInTheDocument();
    expect(await screen.findByText("health data")).toBeInTheDocument();

    backend.down = true;
    // three polling rounds over every query
    for (let round = 0; round < 3; round++) {
      await act(async () => {
        await client.refetchQueries();
      });
    }

    await waitFor(() =>
      expect(
        screen.getAllByText("common.backgroundRefreshFailed"),
      ).toHaveLength(1),
    );
    expect(screen.getByText("backend down")).toBeInTheDocument();
    // the error toast is announced in sonner's live region
    expect(
      screen.getByText("common.backgroundRefreshFailed").closest("[aria-live]"),
    ).not.toBeNull();
    // last good data stays on screen
    expect(screen.getByText("providers data")).toBeInTheDocument();
    expect(screen.getByText("usage data")).toBeInTheDocument();
    expect(screen.getByText("health data")).toBeInTheDocument();
  });

  it("a first-load failure shows no toast (the view renders it inline)", async () => {
    backend.down = true;
    renderApp();
    await act(async () => {
      await Promise.resolve();
    });
    await waitFor(() =>
      expect(screen.getByText("providers loading")).toBeInTheDocument(),
    );
    expect(screen.queryByText("common.backgroundRefreshFailed")).toBeNull();
  });
});
