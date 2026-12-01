import { useState } from "react";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

const vscodeApi = vi.hoisted(() => ({
  getCustomEndpoints: vi.fn(),
  testApiEndpoints: vi.fn(),
  addCustomEndpoint: vi.fn(),
  removeCustomEndpoint: vi.fn(),
}));
vi.mock("@/lib/api/vscode", () => ({ vscodeApi }));

import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import EndpointSpeedTest from "@/components/providers/forms/EndpointSpeedTest";

function pressEscape(
  target: Element = document.activeElement ?? document.body,
) {
  fireEvent.keyDown(target, { key: "Escape", code: "Escape" });
}

function Opener({
  isDirty = false,
  onClose,
}: {
  isDirty?: boolean;
  onClose?: () => void;
}) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button type="button" onClick={() => setOpen(true)}>
        open panel
      </button>
      <FullScreenPanel
        isOpen={open}
        title="Panel title"
        isDirty={isDirty}
        onClose={() => {
          onClose?.();
          setOpen(false);
        }}
        footer={({ requestClose }) => (
          <button type="button" onClick={requestClose}>
            footer cancel
          </button>
        )}
      >
        <input aria-label="first field" />
        <button type="button">inner action</button>
      </FullScreenPanel>
    </>
  );
}

describe("FullScreenPanel accessibility (A11Y-03)", () => {
  it("is a labelled, described modal dialog", async () => {
    const user = userEvent.setup();
    render(<Opener />);
    await user.click(screen.getByText("open panel"));

    const dialog = await screen.findByRole("dialog", { name: "Panel title" });
    expect(dialog).toHaveAttribute("aria-modal", "true");
    expect(dialog).toHaveAccessibleDescription(
      "a11y.fullScreenPanelDescription",
    );
  });

  it("moves focus in, traps Tab inside and restores focus on close", async () => {
    const user = userEvent.setup();
    render(<Opener />);
    const opener = screen.getByText("open panel");
    await user.click(opener);
    const dialog = await screen.findByRole("dialog");

    await waitFor(() =>
      expect(dialog).toContainElement(document.activeElement as HTMLElement),
    );
    // Tab through more stops than the panel has (back, input, inner, footer):
    // focus must never leave the dialog.
    for (let i = 0; i < 6; i++) {
      await user.tab();
      expect(dialog).toContainElement(document.activeElement as HTMLElement);
    }
    await user.tab({ shift: true });
    expect(dialog).toContainElement(document.activeElement as HTMLElement);

    await user.click(within(dialog).getByRole("button", { name: "a11y.back" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() => expect(document.activeElement).toBe(opener));
  });

  it("hides the page behind it from assistive technology", async () => {
    const user = userEvent.setup();
    render(<Opener />);
    await user.click(screen.getByText("open panel"));
    await screen.findByRole("dialog");
    expect(screen.queryByRole("button", { name: "open panel" })).toBeNull();
  });
});

describe("FullScreenPanel unsaved-changes guard (UX-02)", () => {
  it("a clean panel closes at once on Esc", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    render(<Opener onClose={onClose} />);
    await user.click(screen.getByText("open panel"));
    const dialog = await screen.findByRole("dialog");
    pressEscape(dialog);
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(screen.queryByText("common.discardChangesTitle")).toBeNull();
  });

  it("a dirty panel asks on Esc, Back and footer cancel", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    render(<Opener isDirty onClose={onClose} />);
    await user.click(screen.getByText("open panel"));
    const dialog = await screen.findByRole("dialog", { name: "Panel title" });

    pressEscape(dialog);
    expect(
      await screen.findByText("common.discardChangesTitle"),
    ).toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();

    // Esc in the confirm only closes the confirm (top of the stack)
    pressEscape(screen.getByRole("dialog", { name: /discardChangesTitle/ }));
    await waitFor(() =>
      expect(screen.queryByText("common.discardChangesTitle")).toBeNull(),
    );
    expect(onClose).not.toHaveBeenCalled();
    expect(
      screen.getByRole("dialog", { name: "Panel title" }),
    ).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "a11y.back" }));
    await user.click(
      await screen.findByRole("button", { name: "common.keepEditing" }),
    );
    expect(onClose).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "footer cancel" }));
    await user.click(
      await screen.findByRole("button", { name: "common.discardChanges" }),
    );
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("Esc inside a text field does not close the panel", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    render(<Opener onClose={onClose} />);
    await user.click(screen.getByText("open panel"));
    const input = await screen.findByLabelText("first field");
    await user.type(input, "abc");
    pressEscape(input);
    expect(onClose).not.toHaveBeenCalled();
  });
});

describe("nested panels (UX-03)", () => {
  beforeEach(() => {
    vscodeApi.getCustomEndpoints.mockResolvedValue([]);
  });

  function ProviderFormWithSpeedTest({
    onOuterClose,
  }: {
    onOuterClose: () => void;
  }) {
    const [speedTestOpen, setSpeedTestOpen] = useState(false);
    const [name, setName] = useState("");
    return (
      <FullScreenPanel isOpen title="Edit provider" onClose={onOuterClose}>
        <input
          aria-label="provider name"
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <button type="button" onClick={() => setSpeedTestOpen(true)}>
          open speed test
        </button>
        <EndpointSpeedTest
          appId="claude"
          value="https://a.example/"
          onChange={() => {}}
          initialEndpoints={[{ url: "https://a.example" }]}
          visible={speedTestOpen}
          autoSelect={false}
          onAutoSelectChange={() => {}}
          onClose={() => setSpeedTestOpen(false)}
        />
      </FullScreenPanel>
    );
  }

  it("Esc in the speed-test panel closes only it; the form behind keeps its input", async () => {
    const user = userEvent.setup();
    const onOuterClose = vi.fn();
    render(<ProviderFormWithSpeedTest onOuterClose={onOuterClose} />);

    await user.type(screen.getByLabelText("provider name"), "My provider");
    await user.click(screen.getByText("open speed test"));
    const speedTest = await screen.findByRole("dialog", {
      name: "endpointTest.title",
    });
    expect(document.body).toHaveAttribute("data-scroll-locked");

    act(() => {
      (
        within(speedTest).getByRole("button", {
          name: "a11y.back",
        }) as HTMLElement
      ).focus();
    });
    pressEscape();

    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "endpointTest.title" }),
      ).toBeNull(),
    );
    expect(onOuterClose).not.toHaveBeenCalled();
    expect(
      screen.getByRole("dialog", { name: "Edit provider" }),
    ).toBeInTheDocument();
    expect(screen.getByLabelText("provider name")).toHaveValue("My provider");
    // the outer panel still holds the (ref-counted) scroll lock
    expect(document.body).toHaveAttribute("data-scroll-locked");

    // a second Esc now reaches the outer panel
    pressEscape(screen.getByRole("dialog", { name: "Edit provider" }));
    expect(onOuterClose).toHaveBeenCalledTimes(1);
  });
});
