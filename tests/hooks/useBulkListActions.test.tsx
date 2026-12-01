import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, renderHook } from "@testing-library/react";

const toastSuccess = vi.fn();
const toastInfo = vi.fn();
vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    info: (...args: unknown[]) => toastInfo(...args),
    error: vi.fn(),
  },
}));

const notifyErrorMock = vi.fn();
vi.mock("@/lib/errors/notify", () => ({
  notifyError: (...a: unknown[]) => notifyErrorMock(...a),
}));

import {
  useBulkListActions,
  useBulkSelection,
  type BulkListItem,
} from "@/hooks/useBulkListActions";

const items: BulkListItem[] = [
  { id: "a", name: "Alpha", apps: { claude: true, codex: false } },
  { id: "b", name: "Beta", apps: { claude: false, codex: false } },
  { id: "c", name: "Gamma", apps: { claude: false } },
];

describe("useBulkSelection (UX-F4)", () => {
  it("selects, selects all and drops ids that leave the list", () => {
    const { result, rerender } = renderHook(
      ({ ids }) => useBulkSelection(ids),
      { initialProps: { ids: ["a", "b", "c"] } },
    );
    act(() => result.current.setActive(true));
    act(() => result.current.toggle("a", true));
    expect(result.current.isSelected("a")).toBe(true);
    expect(result.current.allSelected).toBe(false);

    act(() => result.current.toggleAll());
    expect(result.current.allSelected).toBe(true);

    rerender({ ids: ["a", "c"] });
    expect(result.current.selected.size).toBe(2);
    expect(result.current.isSelected("b")).toBe(false);

    act(() => result.current.setActive(false));
    expect(result.current.selected.size).toBe(0);
  });
});

describe("useBulkListActions (UX-F4)", () => {
  beforeEach(() => {
    toastSuccess.mockReset();
    toastInfo.mockReset();
    notifyErrorMock.mockReset();
  });

  it("enables only items that are off and reports failures by name", async () => {
    const setApp = vi.fn(async (item: BulkListItem) => {
      if (item.id === "c") throw new Error("locked");
    });
    const { result } = renderHook(() =>
      useBulkListActions({ kind: "skills", setApp, remove: vi.fn() }),
    );

    await act(() => result.current.setAppForMany(items, "claude", true));

    expect(setApp.mock.calls.map(([item]) => item.id)).toEqual(["b", "c"]);
    expect(notifyErrorMock).toHaveBeenCalledWith(
      "bulkList.partialFailure",
      expect.any(Error),
    );
    expect(toastSuccess).toHaveBeenCalledWith(
      "bulkList.enabledFor",
      expect.anything(),
    );
  });

  it("does nothing when every item is already in the target state", async () => {
    const setApp = vi.fn();
    const { result } = renderHook(() =>
      useBulkListActions({ kind: "mcp", setApp, remove: vi.fn() }),
    );
    await act(() => result.current.setAppForMany(items, "codex", false));
    expect(setApp).not.toHaveBeenCalled();
    expect(toastInfo).toHaveBeenCalledWith(
      "bulkList.alreadyDisabled",
      expect.anything(),
    );
  });

  it("deletes and restores only the deleted items on undo", async () => {
    const remove = vi.fn(async (item: BulkListItem) => {
      if (item.id === "b") throw new Error("busy");
    });
    const restore = vi.fn().mockResolvedValue(undefined);
    const { result } = renderHook(() =>
      useBulkListActions({ kind: "mcp", setApp: vi.fn(), remove, restore }),
    );

    await act(() => result.current.deleteMany(items));
    expect(remove).toHaveBeenCalledTimes(3);
    expect(notifyErrorMock).toHaveBeenCalledTimes(1);

    const [key, opts] = toastSuccess.mock.calls[0];
    expect(key).toBe("bulkList.mcp.deleted");
    expect(opts.duration).toBe(8000);
    await act(async () => {
      opts.action.onClick();
    });
    expect(restore.mock.calls.map(([item]) => item.id)).toEqual(["a", "c"]);
  });

  it("offers no undo without a restore function (skills keep backups)", async () => {
    const { result } = renderHook(() =>
      useBulkListActions({
        kind: "skills",
        setApp: vi.fn(),
        remove: vi.fn().mockResolvedValue(undefined),
      }),
    );
    await act(() => result.current.deleteMany(items.slice(0, 1)));
    const [key, opts] = toastSuccess.mock.calls[0];
    expect(key).toBe("bulkList.skills.deleted");
    expect(opts.action).toBeUndefined();
  });
});
