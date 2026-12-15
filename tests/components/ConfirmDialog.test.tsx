import { act, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ConfirmDialog } from "@/components/ConfirmDialog";

function deferred() {
  let resolve!: () => void;
  const promise = new Promise<void>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

const renderDialog = (
  onConfirm: (checked: boolean) => void | Promise<unknown>,
) => {
  render(
    <ConfirmDialog
      isOpen
      title="Delete item"
      message="This cannot be undone."
      confirmText="Delete"
      onConfirm={onConfirm}
      onCancel={vi.fn()}
    />,
  );
  return screen.getByRole("button", { name: "Delete" });
};

describe("ConfirmDialog with a running action (CCS-278)", () => {
  it("runs an async action once and keeps the button disabled until it settles", async () => {
    const request = deferred();
    const onConfirm = vi.fn(() => request.promise);
    const confirm = renderDialog(onConfirm);

    // A double click whose second click lands before React re-renders.
    act(() => {
      confirm.click();
      confirm.click();
    });
    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(confirm).toBeDisabled();
    fireEvent.click(confirm);
    expect(onConfirm).toHaveBeenCalledTimes(1);

    await act(async () => {
      request.resolve();
    });
    expect(confirm).toBeEnabled();
    await act(async () => {
      fireEvent.click(confirm);
    });
    expect(onConfirm).toHaveBeenCalledTimes(2);
  });

  it("leaves the button enabled for a synchronous action", () => {
    const onConfirm = vi.fn();
    const confirm = renderDialog(onConfirm);

    fireEvent.click(confirm);
    fireEvent.click(confirm);

    expect(onConfirm).toHaveBeenCalledTimes(2);
    expect(confirm).toBeEnabled();
  });

  it("ignores Cancel, Escape and outside clicks until the action settles", async () => {
    const request = deferred();
    const onCancel = vi.fn();
    render(
      <ConfirmDialog
        isOpen
        title="Delete item"
        message="This cannot be undone."
        confirmText="Delete"
        onConfirm={() => request.promise}
        onCancel={onCancel}
      />,
    );
    const dialog = screen.getByRole("dialog", { name: "Delete item" });
    const cancel = screen.getByRole("button", { name: "common.cancel" });

    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    expect(cancel).toBeDisabled();
    fireEvent.click(cancel);
    fireEvent.keyDown(dialog, { key: "Escape" });
    fireEvent.pointerDown(document.body);
    expect(onCancel).not.toHaveBeenCalled();

    await act(async () => {
      request.resolve();
    });
    expect(cancel).toBeEnabled();
    fireEvent.keyDown(dialog, { key: "Escape" });
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it("cannot be cancelled while the caller reports the action as pending", () => {
    const onCancel = vi.fn();
    render(
      <ConfirmDialog
        isOpen
        pending
        title="Rotate token"
        message="Clients must be updated."
        onConfirm={vi.fn()}
        onCancel={onCancel}
      />,
    );

    expect(
      screen.getByRole("button", { name: "common.cancel" }),
    ).toBeDisabled();
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(onCancel).not.toHaveBeenCalled();
  });

  it("re-enables the buttons after a rejected action without an unhandled rejection", async () => {
    const unhandled = vi.fn();
    process.on("unhandledRejection", unhandled);
    try {
      let reject!: (reason: unknown) => void;
      const request = new Promise((_, rej) => {
        reject = rej;
      });
      // The caller handles its own failure (toast); the dialog only waits.
      request.catch(() => undefined);
      const confirm = renderDialog(() => request);

      fireEvent.click(confirm);
      expect(confirm).toBeDisabled();
      await act(async () => {
        reject(new Error("delete failed"));
        await new Promise((resolve) => setTimeout(resolve, 0));
      });

      expect(confirm).toBeEnabled();
      expect(
        screen.getByRole("button", { name: "common.cancel" }),
      ).toBeEnabled();
      expect(unhandled).not.toHaveBeenCalled();
    } finally {
      process.off("unhandledRejection", unhandled);
    }
  });
});
