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
});
