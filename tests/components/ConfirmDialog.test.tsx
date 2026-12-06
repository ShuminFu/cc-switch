import { useState } from "react";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ConfirmDialog } from "@/components/ConfirmDialog";

interface Deferred {
  promise: Promise<void>;
  resolve: () => void;
  reject: (error: unknown) => void;
}

function createDeferred(): Deferred {
  let resolve!: () => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<void>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const getConfirmButton = () => screen.getByRole("button", { name: "Delete" });
const getCancelButton = () => screen.getByRole("button", { name: "Keep" });

function renderDialog(
  props: Partial<React.ComponentProps<typeof ConfirmDialog>> = {},
) {
  const onConfirm = props.onConfirm ?? vi.fn();
  const onCancel = props.onCancel ?? vi.fn();
  const utils = render(
    <ConfirmDialog
      isOpen
      title="Delete item"
      message="Are you sure?"
      confirmText="Delete"
      cancelText="Keep"
      {...props}
      onConfirm={onConfirm}
      onCancel={onCancel}
    />,
  );
  return { ...utils, onConfirm, onCancel };
}

describe("ConfirmDialog", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("disables buttons and ignores repeat clicks while async confirm is pending", async () => {
    const deferred = createDeferred();
    const onConfirm = vi.fn(() => deferred.promise);
    renderDialog({ onConfirm });

    fireEvent.click(getConfirmButton());
    // A second click in the same tick (before any re-render) is ignored too.
    fireEvent.click(getConfirmButton());

    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(getConfirmButton()).toBeDisabled();
    expect(getConfirmButton()).toHaveAttribute("aria-busy", "true");
    expect(getCancelButton()).toBeDisabled();

    fireEvent.click(getConfirmButton());
    expect(onConfirm).toHaveBeenCalledTimes(1);

    await act(async () => {
      deferred.resolve();
      await deferred.promise;
    });
  });

  it("re-enables after rejection", async () => {
    const deferred = createDeferred();
    const onConfirm = vi.fn(() => deferred.promise);
    renderDialog({ onConfirm });

    fireEvent.click(getConfirmButton());
    expect(getConfirmButton()).toBeDisabled();

    // Vitest fails the run on an unhandled rejection, so this also asserts
    // that the dialog swallows the rejected promise.
    await act(async () => {
      deferred.reject(new Error("backend failed"));
      await deferred.promise.catch(() => undefined);
    });

    expect(getConfirmButton()).toBeEnabled();
    expect(getConfirmButton()).not.toHaveAttribute("aria-busy");
    expect(getCancelButton()).toBeEnabled();

    // The (already rejected) promise settles again right after the click.
    await act(async () => {
      fireEvent.click(getConfirmButton());
    });
    expect(onConfirm).toHaveBeenCalledTimes(2);
    expect(getConfirmButton()).toBeEnabled();
  });

  it("re-enables after resolve when dialog stays open", async () => {
    const deferred = createDeferred();
    const onConfirm = vi.fn(() => deferred.promise);
    renderDialog({ onConfirm });

    fireEvent.click(getConfirmButton());
    expect(getConfirmButton()).toBeDisabled();

    await act(async () => {
      deferred.resolve();
      await deferred.promise;
    });

    expect(getConfirmButton()).toBeEnabled();
    expect(getCancelButton()).toBeEnabled();
  });

  it("Escape is ignored while pending", async () => {
    const deferred = createDeferred();
    const onConfirm = vi.fn(() => deferred.promise);
    const onCancel = vi.fn();
    renderDialog({ onConfirm, onCancel });

    fireEvent.click(getConfirmButton());
    fireEvent.keyDown(document.activeElement ?? document.body, {
      key: "Escape",
    });
    expect(onCancel).not.toHaveBeenCalled();

    await act(async () => {
      deferred.resolve();
      await deferred.promise;
    });

    // Once settled, Escape cancels again.
    fireEvent.keyDown(document.activeElement ?? document.body, {
      key: "Escape",
    });
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it("sync onConfirm is called once per click", () => {
    const onConfirm = vi.fn();
    renderDialog({ onConfirm });

    fireEvent.click(getConfirmButton());
    fireEvent.click(getConfirmButton());

    expect(onConfirm).toHaveBeenCalledTimes(2);
    expect(getConfirmButton()).toBeEnabled();
    expect(getConfirmButton()).not.toHaveAttribute("aria-busy");
    expect(getCancelButton()).toBeEnabled();
  });

  it("passes checkbox state only when checkbox is rendered", () => {
    const withoutCheckbox = vi.fn();
    const { unmount } = renderDialog({
      onConfirm: withoutCheckbox,
      checkboxDefaultChecked: true,
    });
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
    fireEvent.click(getConfirmButton());
    expect(withoutCheckbox).toHaveBeenCalledWith(false);
    unmount();

    const withCheckbox = vi.fn();
    renderDialog({
      onConfirm: withCheckbox,
      checkboxLabel: "Also delete files",
      checkboxDefaultChecked: true,
    });
    fireEvent.click(getConfirmButton());
    expect(withCheckbox).toHaveBeenLastCalledWith(true);

    fireEvent.click(screen.getByRole("checkbox"));
    fireEvent.click(getConfirmButton());
    expect(withCheckbox).toHaveBeenLastCalledWith(false);
  });

  it("does not warn when the parent unmounts the dialog before the promise settles", async () => {
    const consoleError = vi
      .spyOn(console, "error")
      .mockImplementation(() => undefined);
    const deferred = createDeferred();

    function Parent() {
      const [show, setShow] = useState(true);
      return show ? (
        <ConfirmDialog
          isOpen
          title="Delete item"
          message="Are you sure?"
          confirmText="Delete"
          cancelText="Keep"
          onConfirm={async () => {
            // Like the MCP/Skills/Prompt panels: unmount on success, then settle.
            setShow(false);
            await deferred.promise;
          }}
          onCancel={() => setShow(false)}
        />
      ) : (
        <div data-testid="closed" />
      );
    }

    render(<Parent />);
    fireEvent.click(getConfirmButton());
    expect(await screen.findByTestId("closed")).toBeInTheDocument();

    await act(async () => {
      deferred.resolve();
      await deferred.promise;
    });

    expect(consoleError).not.toHaveBeenCalled();
  });

  it("resets pending when the dialog is closed and reopened", async () => {
    const deferred = createDeferred();
    const onConfirm = vi.fn(() => deferred.promise);
    const onCancel = vi.fn();
    const { rerender } = renderDialog({ onConfirm, onCancel });

    fireEvent.click(getConfirmButton());
    expect(getConfirmButton()).toBeDisabled();

    const dialogProps = {
      title: "Delete item",
      message: "Are you sure?",
      confirmText: "Delete",
      cancelText: "Keep",
      onConfirm,
      onCancel,
    };
    rerender(<ConfirmDialog isOpen={false} {...dialogProps} />);
    rerender(<ConfirmDialog isOpen {...dialogProps} />);

    expect(getConfirmButton()).toBeEnabled();

    // The stale promise settling later must not flip the new session's state.
    const second = createDeferred();
    onConfirm.mockImplementationOnce(() => second.promise);
    fireEvent.click(getConfirmButton());
    expect(getConfirmButton()).toBeDisabled();

    await act(async () => {
      deferred.resolve();
      await deferred.promise;
    });
    expect(getConfirmButton()).toBeDisabled();

    await act(async () => {
      second.resolve();
      await second.promise;
    });
    expect(getConfirmButton()).toBeEnabled();
  });
});
