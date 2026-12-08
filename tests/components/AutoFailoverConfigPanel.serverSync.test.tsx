import type { ReactNode } from "react";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClientProvider, type QueryClient } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AutoFailoverConfigPanel } from "@/components/proxy/AutoFailoverConfigPanel";
import { useProviderEventBridge } from "@/hooks/useProviderEventBridge";
import { useSetAutoFailoverEnabled } from "@/lib/query/failover";
import { useSetProxyTakeoverForApp } from "@/lib/query/proxy";
import type { AppProxyConfig } from "@/types/proxy";
import { emitTauriEvent } from "../msw/tauriMocks";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

// The panel against the real query hooks and the App-level event bridge.
// A tray provider click turns auto-failover off in the backend and emits
// proxy-flags-changed, which refetches ["appProxyConfig", app].

const STORED: AppProxyConfig = {
  appType: "claude",
  enabled: true,
  autoFailoverEnabled: true,
  maxRetries: 3,
  streamingFirstByteTimeout: 60,
  streamingIdleTimeout: 120,
  nonStreamingTimeout: 600,
  circuitFailureThreshold: 5,
  circuitSuccessThreshold: 2,
  circuitTimeoutSeconds: 60,
  circuitErrorRateThreshold: 0.5,
  circuitMinRequests: 10,
};

let backend: AppProxyConfig;
let saved: AppProxyConfig[];

function Bridge({ children }: { children: ReactNode }) {
  useProviderEventBridge();
  return <>{children}</>;
}

const renderPanel = () => {
  const queryClient = createTestQueryClient();
  render(
    <QueryClientProvider client={queryClient}>
      <Bridge>
        <AutoFailoverConfigPanel appType="claude" />
      </Bridge>
    </QueryClientProvider>,
  );
  return queryClient;
};

const input = (id: string) =>
  document.getElementById(`${id}-claude`) as HTMLInputElement;
const maxRetries = () => input("maxRetries");
const idle = () => input("streamingIdle");

/** Wait for the first load and the async event subscriptions. */
const waitForLoaded = async (maxRetriesValue = "3") => {
  await waitFor(() => expect(maxRetries()?.value).toBe(maxRetriesValue));
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
};

/** Backend change made outside the panel, announced like a tray click. */
const externalChange = async (
  queryClient: QueryClient,
  change: Partial<AppProxyConfig>,
) => {
  backend = { ...backend, autoFailoverEnabled: false, ...change };
  act(() => {
    emitTauriEvent("proxy-flags-changed", {
      appType: "claude",
      proxyEnabled: true,
      autoFailoverEnabled: false,
      providerId: "claude-2",
    });
  });
  await waitFor(() =>
    expect(
      queryClient.getQueryData<AppProxyConfig>(["appProxyConfig", "claude"]),
    ).toEqual(backend),
  );
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
};

const clickSave = () =>
  // Test i18n has no resources, so the zh default label is rendered.
  fireEvent.click(screen.getByRole("button", { name: "保存" }));

describe("AutoFailoverConfigPanel with backend changes", () => {
  beforeEach(() => {
    backend = { ...STORED };
    saved = [];
    server.use(
      http.post("http://tauri.local/get_proxy_config_for_app", () =>
        HttpResponse.json(backend),
      ),
      http.post(
        "http://tauri.local/update_proxy_config_for_app",
        async ({ request }) => {
          const { config } = (await request.json()) as {
            config: AppProxyConfig;
          };
          saved.push(config);
          backend = { ...config };
          return HttpResponse.json(null);
        },
      ),
    );
  });

  it("keeps unsaved edits when a tray click turns auto-failover off", async () => {
    const queryClient = renderPanel();
    await waitForLoaded();

    fireEvent.change(maxRetries(), { target: { value: "5" } });
    fireEvent.change(idle(), { target: { value: "300" } });

    await externalChange(queryClient, {});

    expect(maxRetries().value).toBe("5");
    expect(idle().value).toBe("300");
  });

  it("does not turn auto-failover back on when saving after a tray click", async () => {
    const queryClient = renderPanel();
    await waitForLoaded();

    fireEvent.change(maxRetries(), { target: { value: "5" } });
    await externalChange(queryClient, {});
    clickSave();

    await waitFor(() => expect(saved).toHaveLength(1));
    expect(saved[0]).toEqual({
      ...STORED,
      autoFailoverEnabled: false,
      maxRetries: 5,
    });
  });

  it("shows an external change to a field the user has not edited", async () => {
    const queryClient = renderPanel();
    await waitForLoaded();

    fireEvent.change(idle(), { target: { value: "300" } });
    await externalChange(queryClient, { maxRetries: 4 });

    await waitFor(() => expect(maxRetries().value).toBe("4"));
    expect(idle().value).toBe("300");
  });

  it("keeps the inline error of an edited field and drops a replaced one", async () => {
    // An older version stored an idle timeout the validator now rejects.
    backend = { ...backend, streamingIdleTimeout: 30 };
    const queryClient = renderPanel();
    await waitForLoaded();
    expect(idle().value).toBe("30");

    fireEvent.change(maxRetries(), { target: { value: "11" } });
    clickSave();
    await waitFor(() =>
      expect(maxRetries()).toHaveAttribute("aria-invalid", "true"),
    );
    expect(idle()).toHaveAttribute("aria-invalid", "true");
    expect(saved).toHaveLength(0);

    // The untouched idle field follows the backend and loses its stale
    // error; the edited max-retries field keeps its value and error.
    await externalChange(queryClient, { streamingIdleTimeout: 120 });

    await waitFor(() => expect(idle().value).toBe("120"));
    expect(idle()).not.toHaveAttribute("aria-invalid");
    expect(document.getElementById("streamingIdle-claude-error")).toBeNull();
    expect(maxRetries().value).toBe("11");
    expect(maxRetries()).toHaveAttribute("aria-invalid", "true");
    expect(
      document.getElementById("maxRetries-claude-error"),
    ).toHaveTextContent("proxy.autoFailover.rangeError");
  });

  it("seeds the whole form again when the panel switches app", async () => {
    server.use(
      http.post(
        "http://tauri.local/get_proxy_config_for_app",
        async ({ request }) => {
          const { appType } = (await request.json()) as { appType: string };
          return HttpResponse.json(
            appType === "codex"
              ? { ...STORED, appType, maxRetries: 6, streamingIdleTimeout: 180 }
              : backend,
          );
        },
      ),
    );
    const queryClient = createTestQueryClient();
    const panel = (appType: string) => (
      <QueryClientProvider client={queryClient}>
        <AutoFailoverConfigPanel appType={appType} />
      </QueryClientProvider>
    );
    const { rerender } = render(panel("claude"));
    await waitForLoaded();
    fireEvent.change(maxRetries(), { target: { value: "5" } });

    rerender(panel("codex"));

    const codexInput = (id: string) =>
      document.getElementById(`${id}-codex`) as HTMLInputElement;
    await waitFor(() => expect(codexInput("maxRetries")?.value).toBe("6"));
    expect(codexInput("streamingIdle").value).toBe("180");
  });

  it("shows the stored values after its own save and follows later changes", async () => {
    const queryClient = renderPanel();
    await waitForLoaded();

    fireEvent.change(maxRetries(), { target: { value: "05" } });
    clickSave();

    await waitFor(() => expect(saved).toHaveLength(1));
    expect(saved[0].maxRetries).toBe(5);
    await waitFor(() => expect(maxRetries().value).toBe("5"));
    await waitFor(() =>
      expect(
        queryClient.getQueryData<AppProxyConfig>(["appProxyConfig", "claude"])
          ?.maxRetries,
      ).toBe(5),
    );
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });

    // The saved field is in sync again, so a later backend change shows.
    await externalChange(queryClient, { maxRetries: 7 });
    await waitFor(() => expect(maxRetries().value).toBe("7"));
  });
});

// The failover queue manager (auto-switch toggle) sits right above the panel
// in the same tab, and the proxy section with the takeover switches can be
// open at the same time. Both write proxy_config flags the panel saves back,
// so they must refresh the panel's config or a save would revert them.
describe("AutoFailoverConfigPanel next to the flag toggles", () => {
  beforeEach(() => {
    backend = { ...STORED, enabled: false, autoFailoverEnabled: false };
    saved = [];
    server.use(
      http.post("http://tauri.local/get_proxy_config_for_app", () =>
        HttpResponse.json(backend),
      ),
      http.post(
        "http://tauri.local/update_proxy_config_for_app",
        async ({ request }) => {
          const { config } = (await request.json()) as {
            config: AppProxyConfig;
          };
          saved.push(config);
          backend = { ...config };
          return HttpResponse.json(null);
        },
      ),
      http.post(
        "http://tauri.local/set_proxy_takeover_for_app",
        async ({ request }) => {
          const { enabled } = (await request.json()) as { enabled: boolean };
          backend = { ...backend, enabled };
          return HttpResponse.json(null);
        },
      ),
      http.post(
        "http://tauri.local/set_auto_failover_enabled",
        async ({ request }) => {
          const { enabled } = (await request.json()) as { enabled: boolean };
          backend = { ...backend, autoFailoverEnabled: enabled };
          return HttpResponse.json(null);
        },
      ),
    );
  });

  function Toggles() {
    const takeover = useSetProxyTakeoverForApp();
    const failover = useSetAutoFailoverEnabled();
    return (
      <>
        <button
          type="button"
          onClick={() => takeover.mutate({ appType: "claude", enabled: true })}
        >
          takeover-on
        </button>
        <button
          type="button"
          onClick={() => failover.mutate({ appType: "claude", enabled: true })}
        >
          failover-on
        </button>
      </>
    );
  }

  it("does not revert takeover or auto-failover switched on next to it", async () => {
    const queryClient = createTestQueryClient();
    render(
      <QueryClientProvider client={queryClient}>
        <Toggles />
        <AutoFailoverConfigPanel appType="claude" />
      </QueryClientProvider>,
    );
    await waitForLoaded();
    fireEvent.change(maxRetries(), { target: { value: "5" } });

    fireEvent.click(screen.getByText("takeover-on"));
    await waitFor(() =>
      expect(
        queryClient.getQueryData<AppProxyConfig>(["appProxyConfig", "claude"])
          ?.enabled,
      ).toBe(true),
    );
    fireEvent.click(screen.getByText("failover-on"));
    await waitFor(() =>
      expect(
        queryClient.getQueryData<AppProxyConfig>(["appProxyConfig", "claude"])
          ?.autoFailoverEnabled,
      ).toBe(true),
    );
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    // The refetches keep the unsaved edit.
    expect(maxRetries().value).toBe("5");

    clickSave();

    await waitFor(() => expect(saved).toHaveLength(1));
    expect(saved[0]).toEqual({
      ...STORED,
      enabled: true,
      autoFailoverEnabled: true,
      maxRetries: 5,
    });
  });
});
