import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { ConfirmDialog } from "@/components/ConfirmDialog";

vi.mock("sonner", () => ({
  toast: { error: vi.fn(), success: vi.fn(), warning: vi.fn() },
}));

describe("ConfirmDialog (UX-03 / UX-26)", () => {
  it("disables both buttons while an async confirm is pending", async () => {
    let finish: () => void = () => {};
    const onConfirm = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          finish = resolve;
        }),
    );
    const onCancel = vi.fn();
    render(
      <ConfirmDialog
        isOpen
        title="Delete?"
        message="Really delete"
        confirmText="Delete"
        cancelText="Cancel"
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );
    const confirm = screen.getByRole("button", { name: "Delete" });
    fireEvent.click(confirm);
    await waitFor(() => expect(confirm).toBeDisabled());
    expect(screen.getByRole("button", { name: "Cancel" })).toBeDisabled();
    expect(confirm.getAttribute("aria-busy")).toBe("true");

    // A second click while pending is ignored.
    fireEvent.click(confirm);
    expect(onConfirm).toHaveBeenCalledTimes(1);

    finish();
    await waitFor(() => expect(confirm).not.toBeDisabled());
    expect(onCancel).not.toHaveBeenCalled();
  });

  it("passes the checkbox state only when a checkbox is shown", async () => {
    const onConfirm = vi.fn();
    const { rerender } = render(
      <ConfirmDialog
        isOpen
        title="t"
        message="m"
        confirmText="OK"
        checkboxDefaultChecked
        onConfirm={onConfirm}
        onCancel={() => {}}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "OK" }));
    await waitFor(() => expect(onConfirm).toHaveBeenCalledWith(false));

    rerender(
      <ConfirmDialog
        isOpen
        title="t"
        message="m"
        confirmText="OK"
        checkboxLabel="Also remove files"
        checkboxDefaultChecked
        onConfirm={onConfirm}
        onCancel={() => {}}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "OK" }));
    await waitFor(() => expect(onConfirm).toHaveBeenLastCalledWith(true));
  });
});
