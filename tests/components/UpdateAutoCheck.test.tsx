// FEAT-15: the startup update check follows the "Check for updates
// automatically" setting.
import { act, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const checkForUpdate = vi.hoisted(() => vi.fn());
vi.mock("@/lib/updater", () => ({ checkForUpdate }));

const settingsQuery = vi.hoisted(() => ({
  value: { data: undefined, isSuccess: false } as {
    data?: { autoCheckUpdates?: boolean };
    isSuccess: boolean;
  },
}));
vi.mock("@/lib/query", () => ({
  useSettingsQuery: () => settingsQuery.value,
}));

import { UpdateProvider } from "@/contexts/UpdateContext";

describe("startup update check (FEAT-15)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    checkForUpdate.mockReset();
    checkForUpdate.mockResolvedValue({ status: "up-to-date" });
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  const run = async () => {
    const view = render(
      <UpdateProvider>
        <div />
      </UpdateProvider>,
    );
    await act(async () => {
      vi.advanceTimersByTime(1500);
    });
    return view;
  };

  it("checks once shortly after start by default", async () => {
    settingsQuery.value = { data: {}, isSuccess: true };
    const view = await run();
    expect(checkForUpdate).toHaveBeenCalledTimes(1);
    view.rerender(
      <UpdateProvider>
        <div />
      </UpdateProvider>,
    );
    await act(async () => {
      vi.advanceTimersByTime(1500);
    });
    expect(checkForUpdate).toHaveBeenCalledTimes(1);
  });

  it("does not check when the setting is off", async () => {
    settingsQuery.value = {
      data: { autoCheckUpdates: false },
      isSuccess: true,
    };
    await run();
    expect(checkForUpdate).not.toHaveBeenCalled();
  });

  it("waits for settings to load before deciding", async () => {
    settingsQuery.value = { data: undefined, isSuccess: false };
    await run();
    expect(checkForUpdate).not.toHaveBeenCalled();
  });
});
