import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { useDiscardChangesGuard } from "@/hooks/useDiscardChangesGuard";

const renderGuard = () => {
  const onClose = vi.fn();
  const hook = renderHook(() => useDiscardChangesGuard(onClose));
  return { ...hook, onClose };
};

describe("useDiscardChangesGuard", () => {
  it("closes immediately while clean", () => {
    const { result, onClose } = renderGuard();

    act(() => result.current.requestClose());

    expect(onClose).toHaveBeenCalledTimes(1);
    expect(result.current.confirmDialogProps.isOpen).toBe(false);
  });

  it("asks for confirmation while dirty", () => {
    const { result, onClose } = renderGuard();

    act(() => {
      result.current.setDirty(true);
      result.current.requestClose();
    });

    expect(onClose).not.toHaveBeenCalled();
    expect(result.current.confirmDialogProps).toMatchObject({
      isOpen: true,
      variant: "destructive",
      zIndex: "top",
      title: "provider.discardChangesTitle",
      message: "provider.discardChangesMessage",
      confirmText: "provider.discardChangesConfirm",
    });
  });

  it("keeps the panel open when the confirmation is cancelled", () => {
    const { result, onClose } = renderGuard();

    act(() => {
      result.current.setDirty(true);
      result.current.requestClose();
    });
    act(() => result.current.confirmDialogProps.onCancel());

    expect(onClose).not.toHaveBeenCalled();
    expect(result.current.confirmDialogProps.isOpen).toBe(false);

    // Still dirty: the next close attempt asks again.
    act(() => result.current.requestClose());
    expect(result.current.confirmDialogProps.isOpen).toBe(true);
  });

  it("closes and forgets the edits when discarding", () => {
    const { result, onClose } = renderGuard();

    act(() => {
      result.current.setDirty(true);
      result.current.requestClose();
    });
    act(() => result.current.confirmDialogProps.onConfirm(false));

    expect(onClose).toHaveBeenCalledTimes(1);
    expect(result.current.confirmDialogProps.isOpen).toBe(false);

    act(() => result.current.requestClose());
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it("closes immediately again once the form reports clean", () => {
    const { result, onClose } = renderGuard();

    act(() => {
      result.current.setDirty(true);
      result.current.setDirty(false);
      result.current.requestClose();
    });

    expect(onClose).toHaveBeenCalledTimes(1);
    expect(result.current.confirmDialogProps.isOpen).toBe(false);
  });

  it("uses the latest onClose callback", () => {
    const first = vi.fn();
    const second = vi.fn();
    const { result, rerender } = renderHook(
      ({ onClose }) => useDiscardChangesGuard(onClose),
      { initialProps: { onClose: first } },
    );

    rerender({ onClose: second });
    act(() => result.current.requestClose());

    expect(first).not.toHaveBeenCalled();
    expect(second).toHaveBeenCalledTimes(1);
  });
});
