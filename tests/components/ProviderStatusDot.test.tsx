import { describe, expect, it } from "vitest";
import { render, renderHook, screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { ProviderStatusDot } from "@/components/providers/ProviderStatusDot";
import { useProviderStatuses } from "@/hooks/useProviderStatuses";
import {
  PROXY_STATE_QUERY_KEYS,
  useProxyEventBridge,
} from "@/hooks/useProxyEventBridge";
import type { ProviderRuntimeStatus } from "@/lib/api";
import { server } from "../msw/server";
import { emitTauriEvent } from "../msw/tauriMocks";
import { createQueryWrapper } from "../utils/queryWrapper";
import { expectNoSeriousA11yViolations } from "../utils/axe";

const base: ProviderRuntimeStatus = {
  providerId: "p1",
  state: "healthy",
  consecutiveFailures: 0,
  lastError: null,
  lastFailureAt: null,
  rateLimitedUntil: null,
  secondsUntilProbe: null,
};

describe("UX-04 provider status dot", () => {
  it("renders an accessible dot per state with details", async () => {
    const { rerender } = render(
      <ProviderStatusDot
        status={{
          ...base,
          state: "rateLimited",
          consecutiveFailures: 2,
          lastError: "HTTP 429",
          rateLimitedUntil: new Date(Date.now() + 30_000).toISOString(),
        }}
      />,
    );
    const dot = screen.getByRole("img");
    expect(dot).toHaveAttribute("data-state", "rateLimited");
    expect(dot.getAttribute("aria-label")).toContain("ux.status.rateLimited");
    expect(dot.getAttribute("aria-label")).toContain("HTTP 429");
    expect(dot).toHaveAttribute("title", dot.getAttribute("aria-label"));
    await expectNoSeriousA11yViolations();

    rerender(<ProviderStatusDot status={{ ...base, state: "open" }} />);
    expect(screen.getByRole("img")).toHaveAttribute("data-state", "open");

    rerender(<ProviderStatusDot status={{ ...base, state: "unknown" }} />);
    expect(screen.queryByRole("img")).toBeNull();
  });

  it("updates on the proxy-state event without polling", async () => {
    expect(PROXY_STATE_QUERY_KEYS).toContainEqual(["providerStatuses"]);
    let calls = 0;
    let state: ProviderRuntimeStatus["state"] = "healthy";
    server.use(
      http.post("http://tauri.local/get_provider_statuses", () => {
        calls += 1;
        return HttpResponse.json([{ ...base, state }]);
      }),
    );
    const { wrapper } = createQueryWrapper();
    const { result } = renderHook(
      () => {
        useProxyEventBridge();
        return useProviderStatuses("claude");
      },
      { wrapper },
    );
    await waitFor(() => expect(result.current.p1?.state).toBe("healthy"));
    expect(calls).toBe(1);

    // No polling: nothing is refetched while idle.
    await new Promise((r) => setTimeout(r, 150));
    expect(calls).toBe(1);

    state = "open";
    emitTauriEvent("proxy-state-changed", null);
    await waitFor(() => expect(result.current.p1?.state).toBe("open"));
    expect(calls).toBe(2);
  });
});
