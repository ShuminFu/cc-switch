import { renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const handlers = new Map<string, (payload: any) => unknown>();
vi.mock("@/hooks/useTauriEvent", () => ({
  useTauriEvent: (name: string, h: (p: any) => unknown) => {
    handlers.set(name, h);
  },
}));

let switchedCb: ((e: { appType: string }) => Promise<void>) | undefined;
const off = vi.fn();
const updateTrayMenu = vi.fn();
vi.mock("@/lib/api", () => ({
  providersApi: {
    onSwitched: vi.fn(async (cb: any) => {
      switchedCb = cb;
      return off;
    }),
    updateTrayMenu: (...a: unknown[]) => updateTrayMenu(...a),
  },
}));

const toastError = vi.fn();
const toastWarning = vi.fn();
const toastInfo = vi.fn();
vi.mock("sonner", () => ({
  toast: {
    error: (...a: unknown[]) => toastError(...a),
    warning: (...a: unknown[]) => toastWarning(...a),
    info: (...a: unknown[]) => toastInfo(...a),
  },
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

import { useAppEventBridges } from "@/hooks/useAppEventBridges";

function setup(app: "claude" | "codex" = "claude") {
  const client = new QueryClient();
  const invalidate = vi.spyOn(client, "invalidateQueries");
  const refetch = vi.fn().mockResolvedValue(undefined);
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  const hook = renderHook(({ a }) => useAppEventBridges(a, refetch), {
    wrapper,
    initialProps: { a: app },
  });
  return { invalidate, refetch, hook, client };
}

describe("useAppEventBridges (REF-20)", () => {
  beforeEach(() => {
    handlers.clear();
    switchedCb = undefined;
    vi.clearAllMocks();
  });

  it("refetches only when the switched app is the active one", async () => {
    const { refetch } = setup("claude");
    await waitFor(() => expect(switchedCb).toBeDefined());
    await switchedCb!({ appType: "codex" });
    expect(refetch).not.toHaveBeenCalled();
    await switchedCb!({ appType: "claude" });
    expect(refetch).toHaveBeenCalledTimes(1);
  });

  it("unsubscribes the switch listener on unmount", async () => {
    const { hook } = setup();
    await waitFor(() => expect(switchedCb).toBeDefined());
    hook.unmount();
    expect(off).toHaveBeenCalled();
  });

  it("toasts only on automatic sync errors", async () => {
    const { invalidate } = setup();
    const webdav = handlers.get("webdav-sync-status-updated")!;
    await webdav({ source: "manual", status: "error" });
    await webdav({ source: "auto", status: "ok" });
    expect(toastError).not.toHaveBeenCalled();
    await handlers.get("s3-sync-status-updated")!({
      source: "auto",
      status: "error",
      error: "boom",
    });
    expect(toastError).toHaveBeenCalledWith(
      "settings.s3Sync.autoSyncFailedToast",
    );
    expect(invalidate).toHaveBeenCalledTimes(3);
  });

  it("refreshes providers and tray after a universal provider sync, tolerating tray errors", async () => {
    const { invalidate } = setup();
    updateTrayMenu.mockRejectedValueOnce(new Error("tray"));
    const spy = vi.spyOn(console, "error").mockImplementation(() => {});
    await handlers.get("universal-provider-synced")!(undefined);
    expect(invalidate).toHaveBeenCalledTimes(1);
    expect(updateTrayMenu).toHaveBeenCalled();
    spy.mockRestore();
  });

  it("stores scheduled skill update results and notifies (SKILL-F1)", () => {
    const { client } = setup();
    const updates = [{ id: "o/r:s", name: "s", remoteHash: "h" }];
    handlers.get("skill-updates-available")!(updates);
    expect(client.getQueryData(["skills", "updates"])).toEqual(updates);
    expect(toastInfo).toHaveBeenCalledWith(
      "skills.autoCheck.found",
      expect.anything(),
    );
    toastInfo.mockClear();
    handlers.get("skill-updates-available")!([]);
    expect(toastInfo).not.toHaveBeenCalled();
  });

  it("registers every bridged event", () => {
    setup();
    expect([...handlers.keys()].sort()).toEqual([
      "profile-applied",
      "proxy-flags-changed",
      "proxy-official-warning",
      "s3-sync-status-updated",
      "skill-updates-available",
      "universal-provider-synced",
      "webdav-sync-status-updated",
    ]);
  });
});
