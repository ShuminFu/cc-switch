import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import type { Provider } from "@/types";

const toastSuccess = vi.fn();
vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: vi.fn(),
    warning: vi.fn(),
  },
}));

const notifyErrorMock = vi.fn();
vi.mock("@/lib/errors/notify", () => ({
  notifyError: (...a: unknown[]) => notifyErrorMock(...a),
}));

const copyTextMock = vi.fn().mockResolvedValue(undefined);
vi.mock("@/lib/clipboard", () => ({
  copyText: (...a: unknown[]) => copyTextMock(...a),
}));

const deleteMock = vi.fn();
const addMock = vi.fn().mockResolvedValue(true);
const switchMock = vi.fn().mockResolvedValue({ warnings: [] });
const removeFromLiveMock = vi.fn().mockResolvedValue(true);
vi.mock("@/lib/api/providers", () => ({
  providersApi: {
    delete: (...a: unknown[]) => deleteMock(...a),
    add: (...a: unknown[]) => addMock(...a),
    switch: (...a: unknown[]) => switchMock(...a),
    removeFromLiveConfig: (...a: unknown[]) => removeFromLiveMock(...a),
    updateTrayMenu: vi.fn().mockResolvedValue(true),
  },
}));

const addQueueMock = vi.fn().mockResolvedValue(undefined);
const removeQueueMock = vi.fn().mockResolvedValue(undefined);
vi.mock("@/lib/api/failover", () => ({
  failoverApi: {
    addToFailoverQueue: (...a: unknown[]) => addQueueMock(...a),
    removeFromFailoverQueue: (...a: unknown[]) => removeQueueMock(...a),
  },
}));

import { useBulkProviderActions } from "@/components/providers/useBulkProviderActions";

const a: Provider = {
  id: "a",
  name: "Alpha",
  settingsConfig: { env: { KEY: "1" } },
  sortIndex: 1,
};
const b: Provider = { id: "b", name: "Beta", settingsConfig: {}, sortIndex: 2 };

function setup(appId: Parameters<typeof useBulkProviderActions>[0]) {
  const qc = new QueryClient();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={qc}>{children}</QueryClientProvider>
  );
  return renderHook(() => useBulkProviderActions(appId), { wrapper });
}

describe("useBulkProviderActions (UX-F4)", () => {
  beforeEach(() => {
    deleteMock.mockReset().mockResolvedValue(true);
  });

  it("deletes each provider and one undo restores them all unchanged", async () => {
    const { result } = setup("claude");
    await act(async () => {
      await result.current.deleteMany([a, b]);
    });
    expect(deleteMock).toHaveBeenCalledWith("a", "claude");
    expect(deleteMock).toHaveBeenCalledWith("b", "claude");
    expect(toastSuccess).toHaveBeenCalledTimes(1);

    const options = toastSuccess.mock.calls[0][1];
    expect(options.duration).toBe(8000);
    await act(async () => {
      options.action.onClick();
      await new Promise((r) => setTimeout(r, 0));
    });
    expect(addMock).toHaveBeenCalledWith(a, "claude", false);
    expect(addMock).toHaveBeenCalledWith(b, "claude", false);
  });

  it("reports partial failures and only offers undo for what was deleted", async () => {
    deleteMock.mockImplementation(async (id: string) => {
      if (id === "b") throw "in use";
    });
    const { result } = setup("claude");
    await act(async () => {
      await result.current.deleteMany([a, b]);
    });
    expect(notifyErrorMock).toHaveBeenCalledWith(
      "providerBulk.partialFailure",
      "in use",
    );
    expect(toastSuccess).toHaveBeenCalledWith(
      "providerBulk.deleted",
      expect.objectContaining({ duration: 8000 }),
    );
    addMock.mockClear();
    await act(async () => {
      toastSuccess.mock.calls[0][1].action.onClick();
      await new Promise((r) => setTimeout(r, 0));
    });
    expect(addMock).toHaveBeenCalledTimes(1);
    expect(addMock).toHaveBeenCalledWith(a, "claude", false);
  });

  it("adds to / removes from the failover queue and the live config", async () => {
    const { result } = setup("opencode");
    await act(async () => {
      await result.current.addToFailover([a, b]);
      await result.current.removeFromFailover([a]);
      await result.current.addToConfig([b]);
      await result.current.removeFromConfig([a]);
    });
    expect(addQueueMock.mock.calls).toEqual([
      ["opencode", "a"],
      ["opencode", "b"],
    ]);
    expect(removeQueueMock).toHaveBeenCalledWith("opencode", "a");
    expect(switchMock).toHaveBeenCalledWith("b", "opencode");
    expect(removeFromLiveMock).toHaveBeenCalledWith("a", "opencode");
  });

  it("exports the selected providers as JSON to the clipboard", async () => {
    const { result } = setup("claude");
    await act(async () => {
      await result.current.exportMany([a]);
    });
    expect(JSON.parse(copyTextMock.mock.calls[0][0])).toEqual([a]);
    expect(result.current.pending).toBeNull();
  });
});
