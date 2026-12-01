// UX-05: destructive actions — pending confirm (no double submit), silent
// cancel (see useImportExport.test), and undo for provider / MCP deletes.
import { QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  fireEvent,
  render,
  renderHook,
  screen,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { useProviderPageActions } from "@/hooks/useProviderPageActions";
import {
  MCP_DELETE_SCOPE,
  UNDO_WINDOW_MS,
  flushPendingDeletes,
  providerDeleteScope,
  scheduleUndoableDelete,
  usePendingDeletes,
} from "@/lib/undoableDelete";
import type { Provider } from "@/types";
import { createTestQueryClient } from "../utils/testQueryClient";

type ToastAction = { label: string; onClick: () => void };
const toastMock = vi.hoisted(() =>
  Object.assign(vi.fn(), {
    success: vi.fn(),
    error: vi.fn(),
    dismiss: vi.fn(),
  }),
);
vi.mock("sonner", () => ({ toast: toastMock }));

function lastUndoAction(): ToastAction {
  const call = toastMock.mock.calls.at(-1);
  if (!call) throw new Error("no toast");
  return (call[1] as { action: ToastAction }).action;
}

describe("ConfirmDialog pending state (UX-05)", () => {
  it("awaits onConfirm: double-click confirms once, buttons disabled while pending", async () => {
    let resolve!: () => void;
    const onConfirm = vi.fn(() => new Promise<void>((r) => (resolve = r)));
    const onCancel = vi.fn();
    render(
      <ConfirmDialog
        isOpen
        title="Delete?"
        message="m"
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );
    const confirm = screen.getByRole("button", { name: "common.confirm" });
    fireEvent.click(confirm);
    fireEvent.click(confirm);
    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(confirm).toBeDisabled();
    expect(confirm).toHaveAttribute("aria-busy", "true");

    const cancel = screen.getByRole("button", { name: "common.cancel" });
    expect(cancel).toBeDisabled();
    fireEvent.keyDown(confirm, { key: "Escape" });
    expect(onCancel).not.toHaveBeenCalled();

    await act(async () => resolve());
    expect(confirm).not.toBeDisabled();
    fireEvent.click(confirm);
    expect(onConfirm).toHaveBeenCalledTimes(2);
  });

  it("a rejected onConfirm re-enables the dialog without an unhandled rejection", async () => {
    const onConfirm = vi.fn(() => Promise.reject(new Error("boom")));
    render(
      <ConfirmDialog
        isOpen
        title="t"
        message="m"
        onConfirm={onConfirm}
        onCancel={vi.fn()}
      />,
    );
    const confirm = screen.getByRole("button", { name: "common.confirm" });
    await act(async () => {
      fireEvent.click(confirm);
    });
    expect(confirm).not.toBeDisabled();
  });
});

describe("undoable deletes (UX-05)", () => {
  beforeEach(() => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    toastMock.mockClear();
    toastMock.dismiss.mockClear();
  });
  afterEach(async () => {
    await flushPendingDeletes();
    vi.useRealTimers();
  });

  const provider: Provider = {
    id: "p1",
    name: "Relay",
    settingsConfig: {},
  };

  function wrapper({ children }: { children: ReactNode }) {
    return (
      <QueryClientProvider client={createTestQueryClient()}>
        {children}
      </QueryClientProvider>
    );
  }

  function renderProviderPage(deleteProvider: () => Promise<unknown>) {
    return renderHook(
      () => ({
        actions: useProviderPageActions({
          activeApp: "claude",
          providers: { p1: provider },
          refetch: vi.fn(),
          addProvider: vi.fn(),
          deleteProvider,
        }),
        pending: usePendingDeletes(providerDeleteScope("claude")),
      }),
      { wrapper },
    );
  }

  it("provider delete: hidden at once, Undo restores it and never deletes", async () => {
    const deleteProvider = vi.fn(() => Promise.resolve());
    const { result } = renderProviderPage(deleteProvider);
    act(() =>
      result.current.actions.setConfirmAction({ provider, action: "delete" }),
    );
    await act(() => result.current.actions.handleConfirmAction());

    expect(result.current.pending.has("p1")).toBe(true);
    expect(result.current.actions.confirmAction).toBeNull();
    expect(toastMock).toHaveBeenCalledWith(
      "common.deletedWithUndo",
      expect.objectContaining({ duration: UNDO_WINDOW_MS }),
    );

    act(() => lastUndoAction().onClick());
    expect(result.current.pending.has("p1")).toBe(false);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(UNDO_WINDOW_MS + 100);
    });
    expect(deleteProvider).not.toHaveBeenCalled();
  });

  it("provider delete: committed after the undo window", async () => {
    const deleteProvider = vi.fn(() => Promise.resolve());
    const { result } = renderProviderPage(deleteProvider);
    act(() =>
      result.current.actions.setConfirmAction({ provider, action: "delete" }),
    );
    await act(() => result.current.actions.handleConfirmAction());

    await act(async () => {
      await vi.advanceTimersByTimeAsync(UNDO_WINDOW_MS - 1);
    });
    expect(deleteProvider).not.toHaveBeenCalled();
    // The async variant also settles the commit's promise chain, so the
    // assertions below don't race it under a loaded test run.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2);
    });
    expect(deleteProvider).toHaveBeenCalledWith("p1");
    expect(result.current.pending.has("p1")).toBe(false);
  });

  it("a failed commit brings the item back", async () => {
    const commit = vi.fn(() => Promise.reject(new Error("locked")));
    const { result } = renderHook(() => usePendingDeletes(MCP_DELETE_SCOPE));
    act(() =>
      scheduleUndoableDelete({
        scope: MCP_DELETE_SCOPE,
        id: "fetch",
        name: "fetch",
        commit,
      }),
    );
    expect(result.current.has("fetch")).toBe(true);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(UNDO_WINDOW_MS + 1);
    });
    expect(commit).toHaveBeenCalledTimes(1);
    expect(result.current.has("fetch")).toBe(false);
  });

  it("bulk provider delete (UX-07): one undo toast, Undo restores all of them", async () => {
    const deleteProvider = vi.fn(() => Promise.resolve());
    const { result } = renderProviderPage(deleteProvider);
    const second: Provider = { id: "p2", name: "Second", settingsConfig: {} };
    act(() => result.current.actions.handleBulkDelete([provider, second]));

    expect(result.current.pending.has("p1")).toBe(true);
    expect(result.current.pending.has("p2")).toBe(true);
    expect(toastMock).toHaveBeenCalledTimes(1);
    expect(toastMock).toHaveBeenCalledWith(
      "common.deletedManyWithUndo",
      expect.objectContaining({ duration: UNDO_WINDOW_MS }),
    );

    act(() => lastUndoAction().onClick());
    expect(result.current.pending.size).toBe(0);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(UNDO_WINDOW_MS + 100);
    });
    expect(deleteProvider).not.toHaveBeenCalled();
  });

  it("bulk provider delete (UX-07): each one is committed after the window", async () => {
    const deleteProvider = vi.fn(() => Promise.resolve());
    const { result } = renderProviderPage(deleteProvider);
    const second: Provider = { id: "p2", name: "Second", settingsConfig: {} };
    act(() => result.current.actions.handleBulkDelete([provider, second]));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(UNDO_WINDOW_MS + 1);
    });
    expect(deleteProvider).toHaveBeenCalledWith("p1");
    expect(deleteProvider).toHaveBeenCalledWith("p2");
    expect(result.current.pending.size).toBe(0);
  });
});
