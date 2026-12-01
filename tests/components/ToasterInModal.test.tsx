// Toasts stay usable while a modal Radix dialog is open: Radix sets
// `pointer-events: none` on <body> and `aria-hidden` on everything outside
// the dialog; the "Undo" toast must remain clickable and announced.
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { toast } from "sonner";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { Toaster } from "@/components/ui/sonner";
import { ThemeProvider } from "@/components/theme-provider";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";

beforeAll(() => {
  window.matchMedia ??= ((query: string) => ({
    matches: false,
    media: query,
    onchange: null,
    addListener: () => {},
    removeListener: () => {},
    addEventListener: () => {},
    removeEventListener: () => {},
    dispatchEvent: () => false,
  })) as typeof window.matchMedia;
});

afterEach(() => {
  act(() => {
    toast.dismiss();
  });
});

function showUndoToast(onUndo: () => void) {
  act(() => {
    toast("Deleted “Relay”", {
      duration: 60_000,
      action: { label: "Undo", onClick: onUndo },
    });
  });
}

async function expectUsableUndo(onUndo: () => void) {
  const undo = await screen.findByRole("button", { name: "Undo" });
  // Radix made the rest of the page inert for the pointer…
  await waitFor(() => expect(document.body.style.pointerEvents).toBe("none"));
  // …but the toast is still exposed to assistive tech, in a live region…
  expect(undo.closest('[aria-hidden="true"]')).toBeNull();
  expect(undo.closest("[aria-live]")).toHaveAttribute("aria-live", "polite");
  // …and clickable (user-event refuses to click through pointer-events:none).
  await userEvent.click(undo);
  expect(onUndo).toHaveBeenCalledTimes(1);
}

describe("Toaster above modal dialogs", () => {
  it("an Undo toast stays clickable and announced over a FullScreenPanel", async () => {
    const onClose = vi.fn();
    const onUndo = vi.fn();
    render(
      <ThemeProvider defaultTheme="light" storageKey="toaster-test-theme">
        <main>page behind</main>
        <FullScreenPanel isOpen title="Edit provider" onClose={onClose}>
          <input aria-label="name" />
        </FullScreenPanel>
        <Toaster />
      </ThemeProvider>,
    );
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
    expect(screen.getByText("page behind").closest("[aria-hidden]")).not.toBe(
      null,
    );

    showUndoToast(onUndo);
    await expectUsableUndo(onUndo);
    // clicking a toast is not an "outside" click that closes the panel
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("an Undo toast stays clickable over a regular modal Dialog", async () => {
    const onOpenChange = vi.fn();
    const onUndo = vi.fn();
    render(
      <ThemeProvider defaultTheme="light" storageKey="toaster-test-theme">
        <Dialog open onOpenChange={onOpenChange}>
          <DialogContent>
            <DialogTitle>Confirm</DialogTitle>
            <DialogDescription>Body</DialogDescription>
          </DialogContent>
        </Dialog>
        <Toaster />
      </ThemeProvider>,
    );
    showUndoToast(onUndo);
    await expectUsableUndo(onUndo);
    expect(onOpenChange).not.toHaveBeenCalled();
  });
});
