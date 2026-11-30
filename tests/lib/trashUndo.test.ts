import { describe, it, expect, vi, beforeEach } from "vitest";
import type { TFunction } from "i18next";

const invoke = vi.fn();
vi.mock("@/lib/tauri", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/tauri")>()),
  invoke: (...a: unknown[]) => invoke(...a),
}));
const toastSuccess = vi.fn();
const toastError = vi.fn();
vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: (...args: unknown[]) => toastError(...args),
  },
}));

import { undoDeleteAction } from "@/lib/trashUndo";
import { trashApi } from "@/lib/api/trash";

const t = ((key: string) => key) as unknown as TFunction;

describe("UX-15: undo deletes through the trash", () => {
  beforeEach(() => vi.clearAllMocks());

  it("restores the newest matching entry of the right kind and app", async () => {
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "list_trash") {
        return [
          { id: "a", kind: "prompt", app: "codex", itemId: "p1" },
          { id: "b", kind: "prompt", app: "claude", itemId: "p1" },
          { id: "c", kind: "prompt", app: "claude", itemId: "p1" },
        ];
      }
      return undefined;
    });
    expect(await trashApi.restoreLatest("prompt", "p1", "claude")).toBe(true);
    expect(invoke).toHaveBeenCalledWith("restore_trash_item", { id: "b" });
  });

  it("calls onRestored and reports success", async () => {
    invoke.mockImplementation(async (cmd: string) =>
      cmd === "list_trash"
        ? [{ id: "s1", kind: "skill", app: null, itemId: "local:x" }]
        : undefined,
    );
    const onRestored = vi.fn();
    const action = undoDeleteAction(t, "skill", "local:x", { onRestored });
    expect(action.label).toBe("common.undo");
    await action.onClick();
    expect(invoke).toHaveBeenCalledWith("restore_trash_item", { id: "s1" });
    expect(onRestored).toHaveBeenCalled();
    expect(toastSuccess).toHaveBeenCalledWith("trash.undoRestored");
  });

  it("reports when nothing is left to restore", async () => {
    invoke.mockResolvedValue([]);
    const onRestored = vi.fn();
    await undoDeleteAction(t, "profile", "gone", { onRestored }).onClick();
    expect(onRestored).not.toHaveBeenCalled();
    expect(toastError).toHaveBeenCalledWith("trash.undoUnavailable");
  });

  it("reports restore errors", async () => {
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "list_trash") {
        return [
          { id: "u", kind: "universalProvider", app: null, itemId: "u1" },
        ];
      }
      throw new Error("already exists");
    });
    await undoDeleteAction(t, "universalProvider", "u1").onClick();
    expect(toastError).toHaveBeenCalled();
    expect(toastError.mock.calls[0][0]).toBe("trash.undoFailed");
  });
});
