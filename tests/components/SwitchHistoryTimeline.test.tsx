import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import type { SwitchHistoryEntry } from "@/lib/api/providers";
import { SwitchHistoryTimeline } from "@/components/settings/SwitchHistoryTimeline";
import { createTestQueryClient } from "../utils/testQueryClient";
import { useEnLocale } from "../utils/enLocale";

const entry = (
  id: string,
  over: Partial<SwitchHistoryEntry> = {},
): SwitchHistoryEntry => ({
  id,
  app: "claude",
  at: 1_700_000_000_000,
  kind: "switch",
  fromId: "a",
  fromName: "A",
  toId: "b",
  toName: "B",
  files: [],
  source: "manual",
  groupId: null,
  ...over,
});

const entries: SwitchHistoryEntry[] = [
  entry("1", { source: "profile", groupId: "g1" }),
  entry("2", { app: "codex", source: "profile", groupId: "g1" }),
  entry("3", { kind: "unknown", source: "unknown" }),
];

const revertGroup = vi.fn(async (_groupId: string, _target: string) => ({
  entries: [],
  byteIdentical: true,
  warnings: [],
}));

vi.mock("@/lib/api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/api")>()),
  providersApi: {
    listSwitchHistory: vi.fn(async () => entries),
    getSwitchHistoryDiff: vi.fn(async () => []),
    revertSwitchHistory: vi.fn(),
    revertSwitchHistoryGroup: (groupId: string, target: string) =>
      revertGroup(groupId, target),
  },
}));

describe("SwitchHistoryTimeline (CCS-1016, CCS-1304)", () => {
  useEnLocale([
    "switchHistory",
    "settings.lifecycle.history",
    "settings.lifecycle.historyHint",
  ]);

  const renderTimeline = () =>
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <SwitchHistoryTimeline retain={50} onRetainChange={() => {}} />
      </QueryClientProvider>,
    );

  it("shows the source, hides revert for unknown entries and undoes a group", async () => {
    renderTimeline();
    expect(await screen.findAllByText("Profile")).toHaveLength(2);
    expect(screen.getByText("Read-only (newer version)")).toBeInTheDocument();
    // Two revertible entries: one pair of revert buttons each.
    expect(screen.getAllByText("Undo this switch")).toHaveLength(2);

    fireEvent.click(screen.getAllByText("Undo operation")[0]);
    fireEvent.click(await screen.findByText("Restore"));
    await waitFor(() =>
      expect(revertGroup).toHaveBeenCalledWith("g1", "before"),
    );
  });
});
