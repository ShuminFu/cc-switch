import { renderHook, act } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";

const settingsMocks = vi.hoisted(() => ({
  patch: vi.fn().mockResolvedValue(true),
  save: vi.fn().mockResolvedValue(true),
}));
vi.mock("@/lib/api/settings", () => ({ settingsApi: settingsMocks }));

import { useAcknowledgeFlag } from "@/hooks/useAcknowledgeFlag";
import { queryKeys } from "@/lib/query/keys";

describe("useAcknowledgeFlag (CCS-528)", () => {
  it("patches only the flag instead of saving a stale snapshot", async () => {
    const client = new QueryClient();
    // A stale cached snapshot: the tray has since changed showInTray.
    client.setQueryData(queryKeys.settings, {
      showInTray: true,
      usageConfirmed: false,
    });
    const invalidate = vi.spyOn(client, "invalidateQueries");
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );

    const { result } = renderHook(() => useAcknowledgeFlag("usageConfirmed"), {
      wrapper,
    });
    await act(async () => {
      await result.current();
    });

    expect(settingsMocks.save).not.toHaveBeenCalled();
    expect(settingsMocks.patch).toHaveBeenCalledWith({ usageConfirmed: true });
    expect(invalidate).toHaveBeenCalledWith({ queryKey: queryKeys.settings });
  });
});
