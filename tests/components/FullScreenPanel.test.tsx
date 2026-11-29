import { useState } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { useDirtyGuard } from "@/hooks/useDirtyGuard";

function DirtyInput() {
  const [value, setValue] = useState("");
  useDirtyGuard(value !== "");
  return (
    <input
      aria-label="field"
      value={value}
      onChange={(event) => setValue(event.target.value)}
    />
  );
}

describe("FullScreenPanel (CCS-123)", () => {
  it("is exposed as a modal dialog with an accessible name", () => {
    render(
      <FullScreenPanel isOpen title="Edit thing" onClose={vi.fn()}>
        <p>content</p>
      </FullScreenPanel>,
    );

    const dialog = screen.getByRole("dialog", { name: "Edit thing" });
    expect(dialog).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "common.back" }),
    ).toBeInTheDocument();
  });

  it("Escape only closes the top-most nested panel", async () => {
    const outerClose = vi.fn();
    const innerClose = vi.fn();

    render(
      <FullScreenPanel isOpen title="Outer" onClose={outerClose}>
        <FullScreenPanel isOpen title="Inner" onClose={innerClose}>
          <p>inner</p>
        </FullScreenPanel>
      </FullScreenPanel>,
    );

    fireEvent.keyDown(document.activeElement ?? document.body, {
      key: "Escape",
    });

    await waitFor(() => expect(innerClose).toHaveBeenCalledTimes(1));
    expect(outerClose).not.toHaveBeenCalled();
  });

  it("asks for confirmation before closing with unsaved changes", async () => {
    const onClose = vi.fn();

    render(
      <FullScreenPanel isOpen title="Form" onClose={onClose}>
        <DirtyInput />
      </FullScreenPanel>,
    );

    // Clean form: closes immediately.
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    expect(onClose).toHaveBeenCalledTimes(1);
    onClose.mockClear();

    fireEvent.change(screen.getByLabelText("field"), {
      target: { value: "typed" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));

    expect(onClose).not.toHaveBeenCalled();
    expect(
      await screen.findByText("common.unsavedChangesTitle"),
    ).toBeInTheDocument();

    // Cancel keeps the panel open.
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(onClose).not.toHaveBeenCalled();

    // Discard closes it.
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    fireEvent.click(
      await screen.findByRole("button", { name: "common.discardChanges" }),
    );
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("does not close on Escape while typing in an input", () => {
    const onClose = vi.fn();
    render(
      <FullScreenPanel isOpen title="Form" onClose={onClose}>
        <input aria-label="plain" />
      </FullScreenPanel>,
    );

    const input = screen.getByLabelText("plain");
    input.focus();
    fireEvent.keyDown(input, { key: "Escape" });
    expect(onClose).not.toHaveBeenCalled();
  });
});
