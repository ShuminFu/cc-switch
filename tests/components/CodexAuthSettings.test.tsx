import { render, screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it, vi } from "vitest";
import { CodexAuthSettings } from "@/components/settings/CodexAuthSettings";
import type { SettingsFormState } from "@/hooks/useSettings";
import { server } from "../msw/server";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, params?: Record<string, unknown>) =>
      params ? `${key}:${JSON.stringify(params)}` : key,
  }),
}));

const settings = {
  unifyCodexSessionHistory: true,
} as unknown as SettingsFormState;

function mockStatus(status: {
  pendingItems: number;
  failedItems: number;
  failures: string[];
}) {
  server.use(
    http.post("http://tauri.local/get_codex_history_migration_status", () =>
      HttpResponse.json(status),
    ),
  );
}

describe("CodexAuthSettings migration status", () => {
  it("shows pending and failed Codex history migration counts", async () => {
    mockStatus({
      pendingItems: 2,
      failedItems: 1,
      failures: ["/x/rollout.jsonl: boom"],
    });
    render(<CodexAuthSettings settings={settings} onChange={vi.fn()} />);

    const notice = await screen.findByText(
      /settings\.codexHistoryMigrationIncomplete/,
    );
    expect(notice.textContent).toContain('"pending":2');
    expect(notice.textContent).toContain('"failed":1');
    expect(notice.getAttribute("title")).toBe("/x/rollout.jsonl: boom");
  });

  it("shows nothing when the migrations are complete", async () => {
    let requested = false;
    server.use(
      http.post("http://tauri.local/get_codex_history_migration_status", () => {
        requested = true;
        return HttpResponse.json({
          pendingItems: 0,
          failedItems: 0,
          failures: [],
        });
      }),
    );
    render(<CodexAuthSettings settings={settings} onChange={vi.fn()} />);

    await waitFor(() => expect(requested).toBe(true));
    expect(
      screen.queryByText(/settings\.codexHistoryMigrationIncomplete/),
    ).toBeNull();
  });
});
