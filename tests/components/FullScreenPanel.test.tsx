import React from "react";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";

interface NestedProps {
  outerOpen: boolean;
  innerOpen: boolean;
  onCloseOuter?: () => void;
  onCloseInner?: () => void;
}

function NestedPanels({
  outerOpen,
  innerOpen,
  onCloseOuter = () => {},
  onCloseInner = () => {},
}: NestedProps) {
  return (
    <FullScreenPanel isOpen={outerOpen} title="Outer" onClose={onCloseOuter}>
      <button type="button">outer action</button>
      <FullScreenPanel isOpen={innerOpen} title="Inner" onClose={onCloseInner}>
        <button type="button">inner action</button>
      </FullScreenPanel>
    </FullScreenPanel>
  );
}

describe("FullScreenPanel", () => {
  it("Escape with nested panel open closes only the inner panel", () => {
    const onCloseOuter = vi.fn();
    const onCloseInner = vi.fn();
    render(
      <NestedPanels
        outerOpen
        innerOpen
        onCloseOuter={onCloseOuter}
        onCloseInner={onCloseInner}
      />,
    );

    const innerButton = screen.getByRole("button", { name: "inner action" });
    innerButton.focus();
    fireEvent.keyDown(innerButton, { key: "Escape" });

    expect(onCloseInner).toHaveBeenCalledTimes(1);
    expect(onCloseOuter).not.toHaveBeenCalled();
  });

  it("Escape closes panels one level at a time", async () => {
    function Harness() {
      const [outerOpen, setOuterOpen] = React.useState(true);
      const [innerOpen, setInnerOpen] = React.useState(true);
      return (
        <NestedPanels
          outerOpen={outerOpen}
          innerOpen={innerOpen}
          onCloseOuter={() => setOuterOpen(false)}
          onCloseInner={() => setInnerOpen(false)}
        />
      );
    }
    render(<Harness />);

    fireEvent.keyDown(screen.getByRole("button", { name: "inner action" }), {
      key: "Escape",
    });
    // The exit animation keeps the node around for a moment.
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Inner" })).toBeNull(),
    );
    expect(screen.getByRole("dialog", { name: "Outer" })).toBeInTheDocument();

    fireEvent.keyDown(screen.getByRole("button", { name: "outer action" }), {
      key: "Escape",
    });
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Outer" })).toBeNull(),
    );
  });

  it("marks the Escape it handles as consumed", () => {
    const onClose = vi.fn();
    render(
      <FullScreenPanel isOpen title="Panel" onClose={onClose}>
        <button type="button">action</button>
      </FullScreenPanel>,
    );

    const event = new KeyboardEvent("keydown", {
      key: "Escape",
      bubbles: true,
      cancelable: true,
    });
    screen.getByRole("button", { name: "action" }).dispatchEvent(event);

    expect(onClose).toHaveBeenCalledTimes(1);
    expect(event.defaultPrevented).toBe(true);
  });

  it("nested panels keep body scroll locked until the last closes", () => {
    const { rerender } = render(<NestedPanels outerOpen innerOpen />);
    expect(document.body.style.overflow).toBe("hidden");

    rerender(<NestedPanels outerOpen innerOpen={false} />);
    expect(document.body.style.overflow).toBe("hidden");

    rerender(<NestedPanels outerOpen={false} innerOpen={false} />);
    expect(document.body.style.overflow).toBe("");
  });

  it("keeps the stack and scroll lock balanced under StrictMode", () => {
    const onClose = vi.fn();
    const { rerender } = render(
      <React.StrictMode>
        <FullScreenPanel isOpen title="Strict" onClose={onClose}>
          <button type="button">action</button>
        </FullScreenPanel>
      </React.StrictMode>,
    );
    expect(document.body.style.overflow).toBe("hidden");

    fireEvent.keyDown(screen.getByRole("button", { name: "action" }), {
      key: "Escape",
    });
    expect(onClose).toHaveBeenCalledTimes(1);

    rerender(
      <React.StrictMode>
        <FullScreenPanel isOpen={false} title="Strict" onClose={onClose}>
          <button type="button">action</button>
        </FullScreenPanel>
      </React.StrictMode>,
    );
    expect(document.body.style.overflow).toBe("");
  });

  it("exposes dialog role and accessible name", () => {
    render(
      <FullScreenPanel isOpen title="My Panel" onClose={() => {}}>
        <p>content</p>
      </FullScreenPanel>,
    );

    const dialog = screen.getByRole("dialog", { name: "My Panel" });
    expect(dialog).toHaveAttribute("aria-modal", "true");
  });

  it("back button has accessible name", () => {
    const onClose = vi.fn();
    render(
      <FullScreenPanel isOpen title="My Panel" onClose={onClose}>
        <p>content</p>
      </FullScreenPanel>,
    );

    const back = screen.getByRole("button", { name: "common.back" });
    fireEvent.click(back);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("moves focus in on open and restores it on close", async () => {
    function Harness({ open }: { open: boolean }) {
      return (
        <>
          <button type="button">trigger</button>
          <FullScreenPanel isOpen={open} title="Focus" onClose={() => {}}>
            <button type="button">inside</button>
          </FullScreenPanel>
        </>
      );
    }
    const { rerender } = render(<Harness open={false} />);
    const trigger = screen.getByRole("button", { name: "trigger" });
    trigger.focus();
    expect(document.activeElement).toBe(trigger);

    rerender(<Harness open />);
    expect(document.activeElement).toBe(
      screen.getByRole("dialog", { name: "Focus" }),
    );

    rerender(<Harness open={false} />);
    await waitFor(() => expect(document.activeElement).toBe(trigger));
  });

  it("does not steal focus from an autoFocus child", async () => {
    function Harness({ open }: { open: boolean }) {
      return (
        <>
          <button type="button">trigger</button>
          <FullScreenPanel isOpen={open} title="Auto" onClose={() => {}}>
            <input aria-label="name" autoFocus />
          </FullScreenPanel>
        </>
      );
    }
    const { rerender } = render(<Harness open={false} />);
    const trigger = screen.getByRole("button", { name: "trigger" });
    trigger.focus();

    rerender(<Harness open />);
    expect(document.activeElement).toBe(
      screen.getByRole("textbox", { name: "name" }),
    );

    // The trigger captured before the child autofocused is still restored.
    rerender(<Harness open={false} />);
    await waitFor(() => expect(document.activeElement).toBe(trigger));
  });

  it("returns focus into the outer panel when a nested panel closes", async () => {
    function Harness({ innerOpen }: { innerOpen: boolean }) {
      return (
        <FullScreenPanel isOpen title="Outer" onClose={() => {}}>
          <button type="button">open inner</button>
          <FullScreenPanel isOpen={innerOpen} title="Inner" onClose={() => {}}>
            <button type="button">inner action</button>
          </FullScreenPanel>
        </FullScreenPanel>
      );
    }
    const { rerender } = render(<Harness innerOpen={false} />);
    const opener = screen.getByRole("button", { name: "open inner" });
    opener.focus();

    rerender(<Harness innerOpen />);
    expect(document.activeElement).toBe(
      screen.getByRole("dialog", { name: "Inner" }),
    );

    rerender(<Harness innerOpen={false} />);
    await waitFor(() => expect(document.activeElement).toBe(opener));
  });

  it("Tab wraps within the panel", () => {
    render(
      <>
        <button type="button">outside</button>
        <FullScreenPanel isOpen title="Trap" onClose={() => {}}>
          <button type="button">first child</button>
          <button type="button" disabled>
            disabled child
          </button>
          <button type="button">last child</button>
        </FullScreenPanel>
      </>,
    );

    const back = screen.getByRole("button", { name: "common.back" });
    const last = screen.getByRole("button", { name: "last child" });

    last.focus();
    const forward = fireEvent.keyDown(last, { key: "Tab" });
    expect(forward).toBe(false); // default prevented
    expect(document.activeElement).toBe(back);

    fireEvent.keyDown(back, { key: "Tab", shiftKey: true });
    expect(document.activeElement).toBe(last);

    // Tabbing between middle elements is left to the browser.
    const firstChild = screen.getByRole("button", { name: "first child" });
    firstChild.focus();
    expect(fireEvent.keyDown(firstChild, { key: "Tab" })).toBe(true);
    expect(document.activeElement).toBe(firstChild);
  });

  it("Tab from outside targets such as portals is left alone", () => {
    render(
      <>
        <button type="button">portal item</button>
        <FullScreenPanel isOpen title="Trap" onClose={() => {}}>
          <button type="button">child</button>
        </FullScreenPanel>
      </>,
    );
    const outside = screen.getByRole("button", { name: "portal item" });
    outside.focus();
    expect(fireEvent.keyDown(outside, { key: "Tab" })).toBe(true);
    expect(document.activeElement).toBe(outside);
  });

  it("Escape inside an input does not close", () => {
    const onClose = vi.fn();
    render(
      <FullScreenPanel isOpen title="Input" onClose={onClose}>
        <input aria-label="field" />
      </FullScreenPanel>,
    );

    const input = screen.getByRole("textbox", { name: "field" });
    input.focus();
    fireEvent.keyDown(input, { key: "Escape" });
    expect(onClose).not.toHaveBeenCalled();
  });

  it("ignores Escape already handled by a child", () => {
    const onClose = vi.fn();
    render(
      <FullScreenPanel isOpen title="Handled" onClose={onClose}>
        <button
          type="button"
          onKeyDown={(event) => {
            if (event.key === "Escape") event.preventDefault();
          }}
        >
          child
        </button>
      </FullScreenPanel>,
    );

    const child = screen.getByRole("button", { name: "child" });
    act(() => child.focus());
    fireEvent.keyDown(child, { key: "Escape" });
    expect(onClose).not.toHaveBeenCalled();
  });
});
