import React from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";

// In the app the discard confirm plays a 200ms exit animation, so it is still
// mounted (with focus inside it) when the panel closes. jsdom has no
// animations, so this stand-in keeps rendering after it is closed.
vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: ({
    isOpen,
    title,
    confirmText,
    onConfirm,
  }: {
    isOpen: boolean;
    title: string;
    confirmText?: string;
    onConfirm: () => void;
  }) => {
    const [shown, setShown] = React.useState(false);
    React.useEffect(() => {
      if (isOpen) setShown(true);
    }, [isOpen]);
    if (!isOpen && !shown) return null;
    return (
      <div role="dialog" aria-label={title}>
        <button type="button" onClick={() => onConfirm()}>
          {confirmText}
        </button>
      </div>
    );
  },
}));

describe("FullScreenPanel discard confirm focus", () => {
  it("restores focus to the opener after Discard while the confirm is exiting", async () => {
    function Harness() {
      const [open, setOpen] = React.useState(false);
      return (
        <>
          <button type="button" onClick={() => setOpen(true)}>
            trigger
          </button>
          <FullScreenPanel
            isOpen={open}
            title="Dirty"
            onClose={() => setOpen(false)}
            isDirty
          >
            <p>content</p>
          </FullScreenPanel>
        </>
      );
    }
    render(<Harness />);

    const trigger = screen.getByRole("button", { name: "trigger" });
    trigger.focus();
    fireEvent.click(trigger);
    await screen.findByRole("dialog", { name: "Dirty" });

    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    const discard = await screen.findByRole("button", {
      name: "common.discardChanges",
    });
    discard.focus();
    fireEvent.click(discard);

    // The stand-in confirm is still mounted and held focus when the panel closed.
    expect(discard).toBeInTheDocument();
    await waitFor(() => expect(document.activeElement).toBe(trigger));
  });
});
