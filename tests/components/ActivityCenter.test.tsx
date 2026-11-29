import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "i18next";
import en from "@/i18n/locales/en.json";
import type { ActivityEvent } from "@/lib/api";

const list = vi.fn();
const unreadCount = vi.fn();
const markAllRead = vi.fn();
const clear = vi.fn();
vi.mock("@/lib/api", () => ({
  activityApi: {
    list: (...a: unknown[]) => list(...a),
    unreadCount: () => unreadCount(),
    markAllRead: () => markAllRead(),
    clear: () => clear(),
  },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(() => Promise.resolve(() => undefined)),
}));

import {
  ActivityCenter,
  ActivityMessage,
} from "@/components/activity/ActivityCenter";

function renderWithClient(ui: React.ReactElement) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{ui}</QueryClientProvider>,
  );
}

const ev = (
  kind: string,
  payload: Record<string, unknown>,
  app: string | null = "claude",
): ActivityEvent => ({ id: 1, kind, app, payload, createdAt: 0, read: false });

describe("FEAT-15: activity messages", () => {
  beforeEach(async () => {
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
  });

  const cases: Array<[string, ActivityEvent, string]> = [
    [
      "failover_switched",
      ev("failover_switched", { providerId: "b", providerName: "Backup" }),
      "claude: failover switched to Backup",
    ],
    [
      "breaker_opened",
      ev("breaker_opened", { providerId: "p1", providerName: null }),
      "claude: circuit breaker opened for p1",
    ],
    [
      "limit_reached",
      ev("limit_reached", { providerName: "Main" }),
      "claude: Main reached its spending limit",
    ],
    [
      "sync_done",
      ev("sync_done", { service: "WebDAV" }, null),
      "WebDAV sync succeeded again",
    ],
    [
      "sync_failed",
      ev("sync_failed", { service: "S3", error: "timeout" }, null),
      "S3 sync failed: timeout",
    ],
    [
      "migration_done",
      ev("migration_done", { from: 15, to: 16 }, null),
      "Database upgraded from v15 to v16",
    ],
    [
      "import_done",
      ev("import_done", { source: "sql" }, null),
      "Configuration imported",
    ],
  ];

  it.each(cases)("renders %s", (kind, event, text) => {
    render(<ActivityMessage event={event} />);
    expect(screen.getByTestId(`activity-${kind}`).textContent).toBe(text);
  });
});

describe("FEAT-15: activity center", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("shows the unread badge, lists events and marks all read", async () => {
    unreadCount.mockResolvedValue(2);
    list.mockResolvedValue([
      ev("sync_failed", { service: "S3", error: "x" }, null),
    ]);
    markAllRead.mockResolvedValue(2);

    renderWithClient(<ActivityCenter />);
    expect((await screen.findByTestId("activity-unread")).textContent).toBe(
      "2",
    );

    fireEvent.click(screen.getByRole("button", { name: /activity/i }));
    expect(await screen.findByTestId("activity-sync_failed")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /mark all read/i }));
    await waitFor(() => expect(markAllRead).toHaveBeenCalled());
  });
});
