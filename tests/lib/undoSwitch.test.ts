import { beforeEach, describe, expect, it, vi } from "vitest";
import { QueryClient } from "@tanstack/react-query";

const api = vi.hoisted(() => ({
  listSwitchHistory: vi.fn(),
  revertSwitchHistory: vi.fn(),
  revertSwitchHistoryGroup: vi.fn(),
}));

vi.mock("@/lib/api", () => ({
  providersApi: {
    listSwitchHistory: (...a: unknown[]) => api.listSwitchHistory(...a),
    revertSwitchHistory: (...a: unknown[]) => api.revertSwitchHistory(...a),
    revertSwitchHistoryGroup: (...a: unknown[]) =>
      api.revertSwitchHistoryGroup(...a),
  },
}));

import { undoSwitch } from "@/lib/undoSwitch";
import { buildPaletteActions } from "@/components/palette/paletteActions";

const RESULT = { entries: [], byteIdentical: true, warnings: [] };

describe("undo a switch (CCS-1305)", () => {
  beforeEach(() => {
    Object.values(api).forEach((fn) => fn.mockReset());
    api.revertSwitchHistory.mockResolvedValue(RESULT);
    api.revertSwitchHistoryGroup.mockResolvedValue(RESULT);
  });

  it("reverts the latest entry and invalidates the list and the history", async () => {
    api.listSwitchHistory.mockResolvedValue([
      { id: "latest", app: "claude" },
      { id: "older", app: "claude" },
    ]);
    const client = new QueryClient();
    const invalidate = vi.spyOn(client, "invalidateQueries");
    await expect(undoSwitch(client)).resolves.toBe(RESULT);
    expect(api.revertSwitchHistory).toHaveBeenCalledWith("latest", "before");
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ["providers"] });
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ["switchHistory"] });
  });

  it("reverts a whole operation when the latest entry is grouped", async () => {
    api.listSwitchHistory.mockResolvedValue([
      { id: "e1", app: "codex", groupId: "g1" },
    ]);
    await undoSwitch(new QueryClient());
    expect(api.revertSwitchHistoryGroup).toHaveBeenCalledWith("g1", "before");
    expect(api.revertSwitchHistory).not.toHaveBeenCalled();
  });

  it("uses the given entry without listing the history", async () => {
    await undoSwitch(new QueryClient(), { entryId: "e9" });
    expect(api.listSwitchHistory).not.toHaveBeenCalled();
    expect(api.revertSwitchHistory).toHaveBeenCalledWith("e9", "before");
  });

  it("does nothing without history", async () => {
    api.listSwitchHistory.mockResolvedValue([]);
    await expect(undoSwitch(new QueryClient())).resolves.toBeNull();
    expect(api.revertSwitchHistory).not.toHaveBeenCalled();
  });

  it("offers 'Undo last switch' in the command palette", () => {
    const undo = vi.fn();
    const t = ((key: string) => key) as never;
    const host = {
      activeApp: "claude",
      visibleApps: {},
      currentView: "providers",
      hasSkillsSupport: false,
      hasSessionSupport: false,
      providers: {},
      currentProviderId: "",
      enableLocalProxy: false,
      setActiveApp: vi.fn(),
      navigate: vi.fn(),
      openSettings: vi.fn(),
      switchProvider: vi.fn(),
      openAddProvider: vi.fn(),
      runPanelAction: vi.fn(),
      openCheatSheet: vi.fn(),
      openSession: vi.fn(),
    } as never;
    const action = buildPaletteActions(
      t,
      host,
      undefined,
      undefined,
      undo,
    ).find((a) => a.id === "provider.undoLastSwitch");
    expect(action?.label).toBe("palette.undoLastSwitch");
    action?.run();
    expect(undo).toHaveBeenCalledTimes(1);
    expect(
      buildPaletteActions(t, host).some(
        (a) => a.id === "provider.undoLastSwitch",
      ),
    ).toBe(false);
  });
});
