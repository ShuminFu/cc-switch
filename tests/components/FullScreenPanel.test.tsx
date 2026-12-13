import { useState } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";

function NestedPanels({
  onOuterClose,
  onInnerClose,
}: {
  onOuterClose: () => void;
  onInnerClose: () => void;
}) {
  const [outerOpen, setOuterOpen] = useState(false);
  const [innerOpen, setInnerOpen] = useState(false);
  return (
    <>
      <button type="button" onClick={() => setOuterOpen(true)}>
        open-outer
      </button>
      <FullScreenPanel
        isOpen={outerOpen}
        title="Outer"
        onClose={() => {
          onOuterClose();
          setOuterOpen(false);
        }}
      >
        <button type="button" onClick={() => setInnerOpen(true)}>
          open-inner
        </button>
        <FullScreenPanel
          isOpen={innerOpen}
          title="Inner"
          onClose={() => {
            onInnerClose();
            setInnerOpen(false);
          }}
        >
          <p>inner body</p>
        </FullScreenPanel>
      </FullScreenPanel>
    </>
  );
}

describe("FullScreenPanel (real component)", () => {
  it("exposes dialog semantics and a named back button", () => {
    render(
      <FullScreenPanel isOpen title="Edit Provider" onClose={() => {}}>
        <p>body</p>
      </FullScreenPanel>,
    );
    const dialog = screen.getByRole("dialog", { name: "Edit Provider" });
    expect(dialog).toHaveAttribute("aria-modal", "true");
    expect(
      screen.getByRole("button", { name: "common.back" }),
    ).toBeInTheDocument();
  });

  it("closes only the top panel on Escape and keeps the scroll lock until the last one closes", () => {
    const onOuterClose = vi.fn();
    const onInnerClose = vi.fn();
    document.body.style.overflow = "";
    render(
      <NestedPanels onOuterClose={onOuterClose} onInnerClose={onInnerClose} />,
    );

    fireEvent.click(screen.getByText("open-outer"));
    fireEvent.click(screen.getByText("open-inner"));
    expect(document.body.style.overflow).toBe("hidden");

    fireEvent.keyDown(document.body, { key: "Escape" });
    expect(onInnerClose).toHaveBeenCalledTimes(1);
    expect(onOuterClose).not.toHaveBeenCalled();
    expect(document.body.style.overflow).toBe("hidden");

    fireEvent.keyDown(document.body, { key: "Escape" });
    expect(onOuterClose).toHaveBeenCalledTimes(1);
    expect(onInnerClose).toHaveBeenCalledTimes(1);
    expect(document.body.style.overflow).toBe("");
  });

  it("marks a handled Escape as defaultPrevented for global listeners", () => {
    render(
      <FullScreenPanel isOpen title="Panel" onClose={() => {}}>
        <p>body</p>
      </FullScreenPanel>,
    );
    const event = new KeyboardEvent("keydown", {
      key: "Escape",
      bubbles: true,
      cancelable: true,
    });
    document.body.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
  });

  it("moves focus into the panel on open and back to the opener on close", () => {
    render(<NestedPanels onOuterClose={() => {}} onInnerClose={() => {}} />);
    const opener = screen.getByText("open-outer");
    opener.focus();
    fireEvent.click(opener);

    const dialog = screen.getByRole("dialog", { name: "Outer" });
    expect(dialog.contains(document.activeElement)).toBe(true);

    fireEvent.keyDown(document.body, { key: "Escape" });
    expect(document.activeElement).toBe(opener);
  });
});
