import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const mutate = vi.fn();
vi.mock("@/lib/query/queries", () => ({
  useSettingsQuery: () => ({
    data: { language: "en", activityNotifications: ["breaker_opened"] },
  }),
}));
vi.mock("@/lib/query/mutations", () => ({
  useSaveSettingsMutation: () => ({ mutate, isPending: false }),
}));

import { ActivityNotificationSettings } from "@/components/activity/ActivityNotificationSettings";

describe("FEAT-15: per-kind OS notifications", () => {
  it("shows the saved kinds and saves toggles in a stable order", async () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <ActivityNotificationSettings />
      </QueryClientProvider>,
    );
    const breaker = screen.getByLabelText(
      "activity.kindLabels.breaker_opened",
    ) as HTMLInputElement;
    expect(breaker.checked).toBe(true);
    fireEvent.click(
      screen.getByLabelText("activity.kindLabels.failover_switched"),
    );
    await waitFor(() =>
      expect(mutate).toHaveBeenCalledWith(
        expect.objectContaining({
          activityNotifications: ["failover_switched", "breaker_opened"],
        }),
      ),
    );
  });
});
