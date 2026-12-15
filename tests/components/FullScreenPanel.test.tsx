import { useState } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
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

function PanelOverBackground() {
  return (
    <>
      <button type="button">background-before</button>
      <FullScreenPanel
        isOpen
        title="Panel"
        onClose={() => {}}
        footer={<button type="button">save</button>}
      >
        <input aria-label="name" />
        <button type="button" disabled>
          disabled
        </button>
        <button type="button">middle</button>
      </FullScreenPanel>
      <button type="button">background-after</button>
    </>
  );
}

describe("FullScreenPanel focus trap (CCS-294)", () => {
  it("wraps Tab from the last element to the first, and Shift+Tab back", async () => {
    const user = userEvent.setup();
    render(<PanelOverBackground />);
    const back = screen.getByRole("button", { name: "common.back" });
    const save = screen.getByRole("button", { name: "save" });

    save.focus();
    await user.tab();
    expect(document.activeElement).toBe(back);

    await user.tab({ shift: true });
    expect(document.activeElement).toBe(save);
  });

  it.each([
    ["isComposing", { isComposing: true }],
    ["keyCode 229", { keyCode: 229 }],
  ])(
    "leaves a Tab that is part of IME composition alone (%s, CCS-294 follow-up)",
    (_label, init) => {
      render(<PanelOverBackground />);
      const save = screen.getByRole("button", { name: "save" });
      save.focus();

      expect(fireEvent.keyDown(save, { key: "Tab", ...init })).toBe(true);
      expect(document.activeElement).toBe(save);

      // The same Tab outside composition wraps to the first element.
      expect(fireEvent.keyDown(save, { key: "Tab" })).toBe(false);
      expect(document.activeElement).toBe(
        screen.getByRole("button", { name: "common.back" }),
      );
    },
  );

  it("never moves focus to the background with Tab or Shift+Tab", async () => {
    const user = userEvent.setup();
    render(<PanelOverBackground />);
    const dialog = screen.getByRole("dialog", { name: "Panel" });

    for (let i = 0; i < 8; i++) {
      await user.tab();
      expect(dialog.contains(document.activeElement)).toBe(true);
    }
    for (let i = 0; i < 8; i++) {
      await user.tab({ shift: true });
      expect(dialog.contains(document.activeElement)).toBe(true);
    }

    // Focus that got outside is brought back in.
    screen.getByRole("button", { name: "background-after" }).focus();
    await user.tab();
    expect(document.activeElement).toBe(
      screen.getByRole("button", { name: "common.back" }),
    );
  });

  it("keeps Tab inside the top panel of a stack", async () => {
    const user = userEvent.setup();
    render(<NestedPanels onOuterClose={() => {}} onInnerClose={() => {}} />);
    fireEvent.click(screen.getByText("open-outer"));
    fireEvent.click(screen.getByText("open-inner"));
    const inner = screen.getByRole("dialog", { name: "Inner" });

    for (let i = 0; i < 4; i++) {
      await user.tab();
      expect(inner.contains(document.activeElement)).toBe(true);
    }
    await user.tab({ shift: true });
    expect(inner.contains(document.activeElement)).toBe(true);
  });
});
