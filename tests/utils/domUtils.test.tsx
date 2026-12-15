import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { isImeEnter, isSubmitEnter } from "@/utils/domUtils";

// CCS-277: the Enter that commits an IME candidate must not submit.
describe("isSubmitEnter", () => {
  const renderInput = () => {
    const onSubmit = vi.fn();
    render(
      <input
        aria-label="name"
        onKeyDown={(event) => {
          if (isSubmitEnter(event)) onSubmit();
        }}
      />,
    );
    return { input: screen.getByLabelText("name"), onSubmit };
  };

  it("ignores Enter while composing or with keyCode 229", () => {
    const { input, onSubmit } = renderInput();

    fireEvent.keyDown(input, { key: "Enter", isComposing: true });
    fireEvent.keyDown(input, { key: "Enter", keyCode: 229 });
    fireEvent.keyDown(input, { key: "Process", keyCode: 229 });

    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("submits on a plain Enter only", () => {
    const { input, onSubmit } = renderInput();

    fireEvent.keyDown(input, { key: "a" });
    expect(onSubmit).not.toHaveBeenCalled();

    fireEvent.keyDown(input, { key: "Enter", keyCode: 13 });
    expect(onSubmit).toHaveBeenCalledTimes(1);
  });

  it("isImeEnter reads isComposing and keyCode 229", () => {
    const event = (isComposing: boolean, keyCode: number) => ({
      key: "Enter",
      keyCode,
      nativeEvent: { isComposing },
    });
    expect(isImeEnter(event(true, 13))).toBe(true);
    expect(isImeEnter(event(false, 229))).toBe(true);
    expect(isImeEnter(event(false, 13))).toBe(false);
  });
});
