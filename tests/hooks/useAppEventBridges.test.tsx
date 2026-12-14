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

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

function Harness() {
  useAppEventBridges("claude", async () => undefined);
  return null;
}

function renderBridges() {
  const client = new QueryClient();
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
