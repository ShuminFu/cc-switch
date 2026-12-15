import { act, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Toaster } from "sonner";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useAppEventBridges } from "@/hooks/useAppEventBridges";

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
      warningCount: 2,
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
  beforeEach(() => {
    handlers.clear();
    t.mockClear();
  });

  it("names the apps and the error, and says when takeover stays on", async () => {
    renderBridges();
    const handler = handlers.get("proxy-takeover-restore-failed");
    expect(handler).toBeDefined();

    await act(async () => {
      await handler!({
        failures: [
          { appType: "claude", error: "port in use", enabledKept: true },
          { appType: "codex", error: "port in use", enabledKept: true },
        ],
      });
    });

    expect(
      await screen.findByText("notifications.proxyTakeoverRestoreFailed"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("notifications.proxyTakeoverRestoreKept"),
    ).toBeInTheDocument();
    expect(t).toHaveBeenCalledWith("notifications.proxyTakeoverRestoreFailed", {
      apps: "Claude, Codex",
      error: "port in use",
    });
  });

  it("leaves out the retry hint when the app's takeover was turned off", async () => {
    renderBridges();
    const handler = handlers.get("proxy-takeover-restore-failed");

    await act(async () => {
      await handler!({
        failures: [
          { appType: "gemini", error: "missing .env", enabledKept: false },
        ],
      });
    });

    expect(
      await screen.findByText("notifications.proxyTakeoverRestoreFailed"),
    ).toBeInTheDocument();
    expect(
      screen.queryByText("notifications.proxyTakeoverRestoreKept"),
    ).not.toBeInTheDocument();
    expect(t).toHaveBeenCalledWith("notifications.proxyTakeoverRestoreFailed", {
      apps: "Gemini",
      error: "missing .env",
    });
  });
});
