import { useState } from "react";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { isAnyPanelOpen } from "@/lib/panelStack";
import { axeViolations } from "../a11y/axe";

function AddFlow() {
  const [open, setOpen] = useState(false);
  return (
    <>
      <main>
        <button type="button" onClick={() => setOpen(true)}>
          Add
        </button>
        <button type="button">behind</button>
      </main>
      <section aria-live="polite" data-testid="toasts" />
      <FullScreenPanel
        isOpen={open}
        title="Add provider"
        onClose={() => setOpen(false)}
        footer={
          <button type="button" onClick={() => setOpen(false)}>
            Save
          </button>
        }
      >
        <label>
          Name
          <input />
        </label>
      </FullScreenPanel>
    </>
  );
}

describe("FullScreenPanel focus containment (CCS-091)", () => {
  let root: HTMLDivElement;
  beforeEach(() => {
    root = document.createElement("div");
    root.id = "root";
    document.body.appendChild(root);
  });
  afterEach(() => root.remove());

  it("opens as a named dialog, loops Tab inside and returns focus to Add", async () => {
    const user = userEvent.setup();
    render(<AddFlow />, { container: root });
    const add = screen.getByRole("button", { name: "Add" });
    await user.click(add);

    const dialog = screen.getByRole("dialog", { name: "Add provider" });
    const back = screen.getByRole("button", { name: "Back" });
    await waitFor(() => expect(document.activeElement).toBe(back));
    expect(isAnyPanelOpen()).toBe(true);

    // The app behind the panel is inert; the live region stays reachable.
    const main = root.querySelector("main")!;
    expect(main).toHaveAttribute("inert");
    expect(main).toHaveAttribute("aria-hidden", "true");
    expect(screen.getByTestId("toasts")).not.toHaveAttribute("inert");

    // Shift+Tab from the first element wraps to the last one in the panel.
    await user.tab({ shift: true });
    expect(document.activeElement).toBe(
      screen.getByRole("button", { name: "Save" }),
    );
    // Tab from the last element wraps back to the first.
    await user.tab();
    expect(document.activeElement).toBe(back);
    for (let i = 0; i < 6; i += 1) {
      await user.tab();
      expect(dialog.contains(document.activeElement)).toBe(true);
    }

    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(document.activeElement).toBe(add));
    expect(isAnyPanelOpen()).toBe(false);
    expect(main).not.toHaveAttribute("inert");
    expect(main).not.toHaveAttribute("aria-hidden");
  });

  it("keeps the outer panel inert while a nested panel is open", async () => {
    function Nested() {
      const [inner, setInner] = useState(false);
      return (
        <FullScreenPanel isOpen title="outer" onClose={() => {}}>
          <button type="button" onClick={() => setInner(true)}>
            open-inner
          </button>
          <FullScreenPanel
            isOpen={inner}
            title="inner"
            onClose={() => setInner(false)}
          >
            <button type="button" onClick={() => setInner(false)}>
              close-inner
            </button>
          </FullScreenPanel>
        </FullScreenPanel>
      );
    }
    const user = userEvent.setup();
    render(<Nested />, { container: root });
    await user.click(screen.getByText("open-inner"));
    const outer = document.querySelector("[aria-labelledby]") as HTMLElement;
    const dialogs = Array.from(
      document.querySelectorAll<HTMLElement>('[role="dialog"]'),
    );
    expect(dialogs).toHaveLength(2);
    expect(outer).toHaveAttribute("inert");
    expect(dialogs[1]).not.toHaveAttribute("inert");

    await user.click(screen.getByText("close-inner"));
    await waitFor(() => expect(outer).not.toHaveAttribute("inert"));
  });

  it("has no axe violations when open", async () => {
    render(
      <FullScreenPanel isOpen title="Panel" onClose={() => {}}>
        <label>
          Name
          <input />
        </label>
      </FullScreenPanel>,
      { container: root },
    );
    const dialog = screen.getByRole("dialog", { name: "Panel" });
    expect(await axeViolations(dialog)).toEqual([]);
  });
});
