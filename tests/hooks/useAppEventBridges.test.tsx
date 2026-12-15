import { act, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Toaster } from "sonner";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { http, HttpResponse } from "msw";
import { useAppEventBridges } from "@/hooks/useAppEventBridges";
import { server } from "../msw/server";
import { emitTauriEvent } from "../msw/tauriMocks";

type Handler = (payload: unknown) => void | Promise<void>;
const handlers = new Map<string, Handler>();

vi.mock("@/hooks/useTauriEvent", () => ({
  useTauriEvent: (eventName: string, handler: Handler) => {
    handlers.set(eventName, handler);
  },
}));

const { t } = vi.hoisted(() => ({
  t: vi.fn((key: string, _params?: Record<string, unknown>) => key),
}));

type FocusHandler = (event: { payload: boolean }) => void;
const appWindow = vi.hoisted(() => {
  const state = { visible: true, focusHandlers: new Set<FocusHandler>() };
  return { state, isVisible: vi.fn(async () => state.visible) };
});

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    isVisible: appWindow.isVisible,
    onFocusChanged: async (handler: FocusHandler) => {
      appWindow.state.focusHandlers.add(handler);
      return () => {
        appWindow.state.focusHandlers.delete(handler);
      };
    },
  }),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t }),
}));

function Harness() {
  useAppEventBridges("claude", async () => undefined);
  return null;
}

function renderBridges(client = new QueryClient()) {
  return render(
    <QueryClientProvider client={client}>
      <Toaster />
      <Harness />
    </QueryClientProvider>,
  );
}

describe("useAppEventBridges sync conflict toast", () => {
  beforeEach(() => {
    handlers.clear();
  });

  it.each(["webdav-sync-status-updated", "s3-sync-status-updated"])(
    "shows a single conflict toast for repeated %s conflict events",
    async (eventName) => {
      renderBridges();
      const handler = handlers.get(eventName);
      expect(handler).toBeDefined();

      await act(async () => {
        await handler!({ source: "auto", status: "conflict", error: "x" });
        await handler!({ source: "auto", status: "conflict", error: "x" });
        await handler!({ source: "auto", status: "conflict", error: "x" });
      });

      await screen.findByText("settings.syncConflict.toast");
      // Let any duplicate toasts mount before counting.
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 100));
      });
      expect(screen.getAllByText("settings.syncConflict.toast")).toHaveLength(
        1,
      );
    },
  );
});

describe("useAppEventBridges tray failures", () => {
  beforeEach(() => {
    handlers.clear();
  });

  it("shows the backend error when a tray action fails", async () => {
    renderBridges();
    const handler = handlers.get("tray-action-failed");
    expect(handler).toBeDefined();

    await act(async () => {
      await handler!({ appType: "claude", message: "switch refused" });
    });

    expect(
      await screen.findByText("notifications.trayActionFailed"),
    ).toBeInTheDocument();
  });
});

describe("useAppEventBridges tray project results (CCS-270)", () => {
  beforeEach(() => {
    handlers.clear();
    t.mockClear();
  });

  it("lists the warnings of a project applied from the tray", async () => {
    renderBridges();
    const handler = handlers.get("tray-profile-warnings");
    expect(handler).toBeDefined();

    await act(async () => {
      await handler!({
        profileId: "p1",
        scope: "codex",
        warnings: ["[codex] provider 'gone' no longer exists, skipped", "b"],
      });
    });

    expect(
      await screen.findByText("profiles.applyWarnings"),
    ).toBeInTheDocument();
    expect(t).toHaveBeenCalledWith("profiles.applyWarnings", {
      count: 2,
      details: "[codex] provider 'gone' no longer exists, skipped\nb",
    });
  });

  it("stays quiet for a tray project apply without warnings", async () => {
    renderBridges();
    await act(async () => {
      await handlers.get("tray-profile-warnings")!({ warnings: [] });
    });
    expect(t).not.toHaveBeenCalledWith(
      "profiles.applyWarnings",
      expect.anything(),
    );
  });

  it("shows the tray failure toast and refreshes projects when a project click fails", async () => {
    const client = new QueryClient();
    const invalidate = vi.spyOn(client, "invalidateQueries");
    renderBridges(client);

    await act(async () => {
      await handlers.get("tray-action-failed")!({
        scope: "claude",
        message: "Profile not found: p1",
      });
    });

    expect(
      await screen.findByText("notifications.trayActionFailed"),
    ).toBeInTheDocument();
    expect(t).toHaveBeenCalledWith("notifications.trayActionFailed", {
      error: "Profile not found: p1",
    });
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ["profiles"] });
  });
});

describe("useAppEventBridges MCP projection skips", () => {
  beforeEach(() => {
    handlers.clear();
  });

  it("warns the user about servers skipped while writing live config", async () => {
    renderBridges();
    const handler = handlers.get("mcp-projection-skipped");
    expect(handler).toBeDefined();

    await act(async () => {
      await handler!([{ app: "claude", id: "broken", reason: "bad spec" }]);
    });
    expect(
      await screen.findByText("mcp.msg.projectionSkipped"),
    ).toBeInTheDocument();

    await act(async () => {
      await handler!([
        { app: "claude", id: "a", reason: "x" },
        { app: "codex", id: "b", reason: "y" },
      ]);
    });
    expect(
      await screen.findByText("mcp.msg.projectionSkippedMany"),
    ).toBeInTheDocument();
  });
});

describe("useAppEventBridges takeover restore failures", () => {
  const TAKE = "http://tauri.local/take_takeover_restore_failures";

  /** Answer the take command with each batch in turn, then with []. */
  function queueRestoreFailures(...batches: unknown[][]) {
    const calls = { count: 0 };
    server.use(
      http.post(TAKE, () => {
        const batch = batches[calls.count] ?? [];
        calls.count += 1;
        return HttpResponse.json(batch);
      }),
    );
    return calls;
  }

  beforeEach(() => {
    handlers.clear();
    t.mockClear();
    appWindow.state.visible = true;
  });

  it("shows failures launch reported before the UI listened, once", async () => {
    const calls = queueRestoreFailures([
      {
        appType: "claude",
        code: "server_start_failed",
        error: "端口被占用",
        enabledKept: true,
      },
      {
        appType: "codex",
        code: "server_start_failed",
        error: "端口被占用",
        enabledKept: true,
      },
    ]);
    renderBridges();

    expect(
      await screen.findByText("notifications.proxyTakeoverRestoreFailed"),
    ).toBeInTheDocument();
    expect(t).toHaveBeenCalledWith("notifications.proxyTakeoverRestoreFailed", {
      apps: "Claude, Codex",
      reason: "notifications.proxyTakeoverRestoreReason.server_start_failed",
    });
    // The raw backend text is only the detail, next to the retry hint.
    expect(screen.getByText(/端口被占用/)).toBeInTheDocument();
    expect(
      screen.getByText(/notifications\.proxyTakeoverRestoreKept/),
    ).toBeInTheDocument();

    // A later hint finds nothing new: still one toast.
    await act(async () => {
      emitTauriEvent("proxy-takeover-restore-failed", {});
    });
    await waitFor(() => expect(calls.count).toBe(2));
    expect(
      screen.getAllByText("notifications.proxyTakeoverRestoreFailed"),
    ).toHaveLength(1);
  });

  it("takes failures again when the event hints at new ones", async () => {
    const calls = queueRestoreFailures(
      [],
      [
        {
          appType: "gemini",
          code: "live_config_invalid",
          error: "Gemini .env 文件不存在",
          enabledKept: false,
        },
      ],
    );
    renderBridges();
    await waitFor(() => expect(calls.count).toBe(1));
    expect(
      screen.queryByText("notifications.proxyTakeoverRestoreFailed"),
    ).not.toBeInTheDocument();

    await act(async () => {
      emitTauriEvent("proxy-takeover-restore-failed", { failures: [] });
    });

    expect(
      await screen.findByText("notifications.proxyTakeoverRestoreFailed"),
    ).toBeInTheDocument();
    expect(t).toHaveBeenCalledWith("notifications.proxyTakeoverRestoreFailed", {
      apps: "Gemini",
      reason: "notifications.proxyTakeoverRestoreReason.live_config_invalid",
    });
    // Turned off, so no retry hint; the raw text stays as detail.
    expect(
      screen.queryByText(/notifications\.proxyTakeoverRestoreKept/),
    ).not.toBeInTheDocument();
    expect(screen.getByText(/Gemini \.env 文件不存在/)).toBeInTheDocument();
  });

  it("takes failures only once a window that launch hid is shown", async () => {
    // Silent startup: a toast shown now would time out before anyone looks.
    appWindow.state.visible = false;
    const calls = queueRestoreFailures([
      {
        appType: "claude",
        code: "server_start_failed",
        error: "端口被占用",
        enabledKept: true,
      },
    ]);
    renderBridges();
    await waitFor(() => expect(appWindow.isVisible).toHaveBeenCalledTimes(1));
    await act(async () => {
      emitTauriEvent("proxy-takeover-restore-failed", {});
    });
    await waitFor(() => expect(appWindow.isVisible).toHaveBeenCalledTimes(2));
    await act(async () => {
      await Promise.all(
        appWindow.isVisible.mock.results.map((result) => result.value),
      );
    });
    expect(calls.count).toBe(0);
    expect(
      screen.queryByText("notifications.proxyTakeoverRestoreFailed"),
    ).not.toBeInTheDocument();

    // Opening the window from the tray shows and focuses it.
    appWindow.state.visible = true;
    await act(async () => {
      appWindow.state.focusHandlers.forEach((handler) =>
        handler({ payload: true }),
      );
    });

    expect(
      await screen.findByText("notifications.proxyTakeoverRestoreFailed"),
    ).toBeInTheDocument();
    expect(calls.count).toBe(1);
  });

  it("puts the retry hint and each distinct error on a line of its own", async () => {
    queueRestoreFailures([
      {
        appType: "claude",
        code: "server_start_failed",
        error: "端口被占用",
        enabledKept: true,
      },
      {
        appType: "codex",
        code: "live_config_invalid",
        error: "config.toml 无法解析",
        enabledKept: false,
      },
    ]);
    renderBridges();

    expect(
      await screen.findByText("notifications.proxyTakeoverRestoreFailed"),
    ).toBeInTheDocument();
    // Exact matches: lines joined in one text node would match none of them.
    expect(
      screen.getByText("notifications.proxyTakeoverRestoreKept"),
    ).toBeInTheDocument();
    expect(screen.getByText("端口被占用")).toBeInTheDocument();
    expect(screen.getByText("config.toml 无法解析")).toBeInTheDocument();
  });
});
