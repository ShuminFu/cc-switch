import { act, render, renderHook, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LiveAnnouncer } from "@/components/LiveAnnouncer";
import { useShellAnnouncements } from "@/components/app/useShellAnnouncements";
import { announce } from "@/lib/announce";
import type { Provider } from "@/types";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

const flush = () =>
  act(() => {
    vi.advanceTimersByTime(100);
  });

describe("LiveAnnouncer (CCS-733)", () => {
  it("renders polite and assertive messages into live regions", () => {
    render(<LiveAnnouncer />);
    const polite = screen.getByTestId("live-region-polite");
    expect(polite).toHaveAttribute("aria-live", "polite");
    act(() => announce("Proxy started"));
    flush();
    expect(polite).toHaveTextContent("Proxy started");

    act(() => announce("Switch failed", "assertive"));
    flush();
    expect(screen.getByRole("alert")).toHaveTextContent("Switch failed");
  });
});

const providers = {
  a: { id: "a", name: "Alpha" },
  b: { id: "b", name: "Beta" },
} as unknown as Record<string, Provider>;

describe("useShellAnnouncements (CCS-733)", () => {
  it("announces provider switches, app switches and proxy state", () => {
    render(<LiveAnnouncer />);
    const region = screen.getByTestId("live-region-polite");
    const base = {
      activeApp: "claude" as const,
      providers,
      currentProviderId: "a",
      providersReady: true,
      isProxyRunning: false,
      takeoverEnabled: false,
    };
    const { rerender } = renderHook((props) => useShellAnnouncements(props), {
      initialProps: base,
    });
    flush();
    // Nothing on first render.
    expect(region).toHaveTextContent("");

    rerender({ ...base, currentProviderId: "b" });
    flush();
    expect(region).toHaveTextContent("a11y.providerActive");

    rerender({ ...base, currentProviderId: "b", isProxyRunning: true });
    flush();
    expect(region).toHaveTextContent("a11y.proxyStarted");

    rerender({
      ...base,
      currentProviderId: "b",
      isProxyRunning: true,
      takeoverEnabled: true,
    });
    flush();
    expect(region).toHaveTextContent("a11y.takeoverOn");

    rerender({
      ...base,
      activeApp: "codex" as never,
      currentProviderId: "b",
      providersReady: false,
      isProxyRunning: true,
      takeoverEnabled: false,
    });
    flush();
    expect(region).toHaveTextContent("a11y.appChanged");

    // The new app's list arriving is not a "switch".
    rerender({
      ...base,
      activeApp: "codex" as never,
      currentProviderId: "a",
      providersReady: true,
      isProxyRunning: true,
      takeoverEnabled: false,
    });
    flush();
    expect(region).toHaveTextContent("a11y.appChanged");
  });
});
