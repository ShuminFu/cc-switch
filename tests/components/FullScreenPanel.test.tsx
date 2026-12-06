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

  describe("unsaved changes guard", () => {
    const discardTitle = "common.unsavedChangesTitle";

    it("clean panel closes immediately via back button", () => {
      const onClose = vi.fn();
      render(
        <FullScreenPanel isOpen title="Clean" onClose={onClose} isDirty={false}>
          <p>content</p>
        </FullScreenPanel>,
      );

      fireEvent.click(screen.getByRole("button", { name: "common.back" }));
      expect(onClose).toHaveBeenCalledTimes(1);
      expect(screen.queryByRole("dialog", { name: discardTitle })).toBeNull();
    });

    it("dirty panel asks before closing via back button", async () => {
      const onClose = vi.fn();
      render(
        <FullScreenPanel isOpen title="Dirty" onClose={onClose} isDirty>
          <p>content</p>
        </FullScreenPanel>,
      );

      fireEvent.click(screen.getByRole("button", { name: "common.back" }));
      expect(
        await screen.findByRole("dialog", { name: discardTitle }),
      ).toBeInTheDocument();
      expect(onClose).not.toHaveBeenCalled();

      // Keep editing: the confirm closes and the panel stays.
      fireEvent.click(
        screen.getByRole("button", { name: "common.keepEditing" }),
      );
      await waitFor(() =>
        expect(screen.queryByRole("dialog", { name: discardTitle })).toBeNull(),
      );
      expect(onClose).not.toHaveBeenCalled();
      expect(screen.getByRole("dialog", { name: "Dirty" })).toBeInTheDocument();

      // Discard: closes the panel.
      fireEvent.click(screen.getByRole("button", { name: "common.back" }));
      fireEvent.click(
        await screen.findByRole("button", { name: "common.discardChanges" }),
      );
      expect(onClose).toHaveBeenCalledTimes(1);
    });

    it("dirty panel asks before closing via Escape", async () => {
      const onClose = vi.fn();
      render(
        <FullScreenPanel isOpen title="Dirty" onClose={onClose} isDirty>
          <button type="button">action</button>
        </FullScreenPanel>,
      );

      const action = screen.getByRole("button", { name: "action" });
      action.focus();
      fireEvent.keyDown(action, { key: "Escape" });

      expect(
        await screen.findByRole("dialog", { name: discardTitle }),
      ).toBeInTheDocument();
      expect(onClose).not.toHaveBeenCalled();
    });

    it("Escape on discard confirm keeps panel open", async () => {
      const onClose = vi.fn();
      render(
        <FullScreenPanel isOpen title="Dirty" onClose={onClose} isDirty>
          <button type="button">action</button>
        </FullScreenPanel>,
      );

      fireEvent.click(screen.getByRole("button", { name: "common.back" }));
      const confirm = await screen.findByRole("dialog", { name: discardTitle });

      const focused =
        document.activeElement && confirm.contains(document.activeElement)
          ? (document.activeElement as HTMLElement)
          : confirm;
      fireEvent.keyDown(focused, { key: "Escape" });

      await waitFor(() =>
        expect(screen.queryByRole("dialog", { name: discardTitle })).toBeNull(),
      );
      expect(onClose).not.toHaveBeenCalled();
      expect(screen.getByRole("dialog", { name: "Dirty" })).toBeInTheDocument();
    });

    it("Keep editing returns focus to where it was before the confirm", async () => {
      render(
        <FullScreenPanel isOpen title="Dirty" onClose={vi.fn()} isDirty>
          <button type="button">action</button>
        </FullScreenPanel>,
      );

      const action = screen.getByRole("button", { name: "action" });
      action.focus();
      fireEvent.keyDown(action, { key: "Escape" });
      await screen.findByRole("dialog", { name: discardTitle });

      fireEvent.click(
        screen.getByRole("button", { name: "common.keepEditing" }),
      );
      await waitFor(() =>
        expect(screen.queryByRole("dialog", { name: discardTitle })).toBeNull(),
      );
      // The confirm has no Radix trigger, so Radix itself restores nothing.
      await waitFor(() => expect(document.activeElement).toBe(action));
    });

    it("dirty flag can be cleared, after which the panel closes directly", () => {
      const onClose = vi.fn();
      const { rerender } = render(
        <FullScreenPanel isOpen title="Saved" onClose={onClose} isDirty>
          <button type="button">action</button>
        </FullScreenPanel>,
      );
      rerender(
        <FullScreenPanel isOpen title="Saved" onClose={onClose} isDirty={false}>
          <button type="button">action</button>
        </FullScreenPanel>,
      );

      const action = screen.getByRole("button", { name: "action" });
      fireEvent.keyDown(action, { key: "Escape" });
      expect(onClose).toHaveBeenCalledTimes(1);
    });
  });

  describe("Mod+S", () => {
    it("Mod+S calls onSave and preventDefaults", () => {
      const onSave = vi.fn();
      render(
        <FullScreenPanel isOpen title="Save" onClose={() => {}} onSave={onSave}>
          <textarea aria-label="body" />
        </FullScreenPanel>,
      );

      const body = screen.getByRole("textbox", { name: "body" });
      body.focus();
      expect(fireEvent.keyDown(body, { key: "s", ctrlKey: true })).toBe(false);
      expect(onSave).toHaveBeenCalledTimes(1);

      expect(fireEvent.keyDown(body, { key: "S", metaKey: true })).toBe(false);
      expect(onSave).toHaveBeenCalledTimes(2);

      // Plain "s" is just typing.
      expect(fireEvent.keyDown(body, { key: "s" })).toBe(true);
      expect(onSave).toHaveBeenCalledTimes(2);
    });

    it("Mod+S ignored when saveDisabled or repeat", () => {
      const onSave = vi.fn();
      const { rerender } = render(
        <FullScreenPanel
          isOpen
          title="Save"
          onClose={() => {}}
          onSave={onSave}
          saveDisabled
        >
          <button type="button">action</button>
        </FullScreenPanel>,
      );
      const action = screen.getByRole("button", { name: "action" });

      // Still swallowed so the webview never runs its own save action.
      expect(fireEvent.keyDown(action, { key: "s", ctrlKey: true })).toBe(
        false,
      );
      expect(onSave).not.toHaveBeenCalled();

      rerender(
        <FullScreenPanel isOpen title="Save" onClose={() => {}} onSave={onSave}>
          <button type="button">action</button>
        </FullScreenPanel>,
      );
      expect(
        fireEvent.keyDown(action, { key: "s", ctrlKey: true, repeat: true }),
      ).toBe(false);
      expect(onSave).not.toHaveBeenCalled();

      fireEvent.keyDown(action, { key: "s", ctrlKey: true });
      expect(onSave).toHaveBeenCalledTimes(1);
    });

    it("Mod+S is left alone when the panel has no onSave", () => {
      render(
        <FullScreenPanel isOpen title="No save" onClose={() => {}}>
          <button type="button">action</button>
        </FullScreenPanel>,
      );
      const action = screen.getByRole("button", { name: "action" });
      expect(fireEvent.keyDown(action, { key: "s", ctrlKey: true })).toBe(true);
    });

    it("Mod+S only reaches the top-most panel", () => {
      const onSaveOuter = vi.fn();
      const onSaveInner = vi.fn();
      render(
        <FullScreenPanel
          isOpen
          title="Outer"
          onClose={() => {}}
          onSave={onSaveOuter}
        >
          <FullScreenPanel
            isOpen
            title="Inner"
            onClose={() => {}}
            onSave={onSaveInner}
          >
            <button type="button">inner action</button>
          </FullScreenPanel>
        </FullScreenPanel>,
      );

      fireEvent.keyDown(screen.getByRole("button", { name: "inner action" }), {
        key: "s",
        ctrlKey: true,
      });
      expect(onSaveInner).toHaveBeenCalledTimes(1);
      expect(onSaveOuter).not.toHaveBeenCalled();
    });

    it("Mod+S does nothing while the discard confirm is open", async () => {
      const onSave = vi.fn();
      render(
        <FullScreenPanel
          isOpen
          title="Dirty"
          onClose={() => {}}
          isDirty
          onSave={onSave}
        >
          <button type="button">action</button>
        </FullScreenPanel>,
      );

      fireEvent.click(screen.getByRole("button", { name: "common.back" }));
      const confirm = await screen.findByRole("dialog", {
        name: "common.unsavedChangesTitle",
      });
      fireEvent.keyDown(confirm, { key: "s", ctrlKey: true });
      expect(onSave).not.toHaveBeenCalled();
    });
  });
});
