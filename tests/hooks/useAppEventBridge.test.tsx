import { act, render } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { emitTauriEvent, tauriListenerCount } from "../msw/tauriMocks";
import { createTestQueryClient } from "../utils/testQueryClient";
import { queryKeys } from "@/lib/query/keys";
import type { AppId } from "@/lib/api";

vi.mock("@/hooks/useDesktopNotifications", () => ({
  useDesktopNotifications: () => undefined,
}));
const listenSpy = vi.hoisted(() => ({ calls: [] as string[] }));
vi.mock("@/lib/safeListen", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/safeListen")>();
  return {
    safeListen: (
      event: string,
      handler: Parameters<typeof actual.safeListen>[1],
    ) => {
      listenSpy.calls.push(event);
      return actual.safeListen(event, handler);
    },
  };
});

import { useAppEventBridge } from "@/hooks/useAppEventBridge";

// App re-renders the bridge with every active-app change.
function Harness({ activeApp }: { activeApp: AppId }) {
  useAppEventBridge();
  return <span data-app={activeApp} />;
}

async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

describe("provider-switched bridge (CCS-1031)", () => {
  it("a codex switch while claude is active invalidates codex's list and history", async () => {
    const client = createTestQueryClient();
    const invalidate = vi.spyOn(client, "invalidateQueries");
    render(
      <QueryClientProvider client={client}>
        <Harness activeApp="claude" />
      </QueryClientProvider>,
    );
    await settle();

    await act(async () => {
      emitTauriEvent("provider-switched", {
        appType: "codex",
        providerId: "p2",
      });
    });

    const keys = invalidate.mock.calls.map(([filters]) => filters?.queryKey);
    expect(keys).toEqual(
      expect.arrayContaining([
        queryKeys.providers.list("codex"),
        queryKeys.switchHistory.all,
        queryKeys.quickSwitch.entries,
        queryKeys.providerHealth.dashboard,
      ]),
    );
    expect(keys).not.toContainEqual(queryKeys.providers.list("claude"));
  });

  it("subscribes once across active-app changes", async () => {
    listenSpy.calls.length = 0;
    const client = createTestQueryClient();
    const view = render(
      <QueryClientProvider client={client}>
        <Harness activeApp="claude" />
      </QueryClientProvider>,
    );
    await settle();
    for (const app of ["codex", "gemini", "claude"] as AppId[]) {
      view.rerender(
        <QueryClientProvider client={client}>
          <Harness activeApp={app} />
        </QueryClientProvider>,
      );
      await settle();
    }
    expect(
      listenSpy.calls.filter((event) => event === "provider-switched"),
    ).toHaveLength(1);
    expect(tauriListenerCount("provider-switched")).toBe(1);
    view.unmount();
    expect(tauriListenerCount("provider-switched")).toBe(0);
  });
});
