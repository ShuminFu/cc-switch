import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

import { SessionSearchInput } from "@/components/sessions/SessionSearchInput";

function setup(value: string) {
  const onChange = vi.fn();
  const onClose = vi.fn();
  render(
    <SessionSearchInput
      inputRef={null}
      value={value}
      onChange={onChange}
      onClose={onClose}
    />,
  );
  return {
    onChange,
    onClose,
    input: screen.getByPlaceholderText("sessionManager.searchPlaceholder"),
  };
}

describe("SessionSearchInput (REF-22)", () => {
  it("typing reports the new value", () => {
    const { onChange, input } = setup("");
    fireEvent.change(input, { target: { value: "deploy" } });
    expect(onChange).toHaveBeenCalledWith("deploy");
  });

  it("Escape and the close button both close and clear", () => {
    const first = setup("deploy");
    fireEvent.keyDown(first.input, { key: "Escape" });
    expect(first.onClose).toHaveBeenCalledTimes(1);
    expect(first.onChange).toHaveBeenCalledWith("");

    fireEvent.click(screen.getByRole("button", { name: "a11y.closeSearch" }));
    expect(first.onClose).toHaveBeenCalledTimes(2);
  });

  it("blur closes only when the query is empty", () => {
    const empty = setup("   ");
    fireEvent.blur(empty.input);
    expect(empty.onClose).toHaveBeenCalledTimes(1);
    expect(empty.onChange).not.toHaveBeenCalled();
  });

  it("blur keeps a non-empty query open", () => {
    const { onClose, input } = setup("deploy");
    fireEvent.blur(input);
    expect(onClose).not.toHaveBeenCalled();
  });

  it("takes focus on mount and still fills the caller's ref (DEP-04)", () => {
    const inputRef = { current: null as HTMLInputElement | null };
    render(
      <SessionSearchInput
        inputRef={inputRef}
        value=""
        onChange={vi.fn()}
        onClose={vi.fn()}
      />,
    );
    const input = screen.getByPlaceholderText(
      "sessionManager.searchPlaceholder",
    );
    expect(document.activeElement).toBe(input);
    expect(inputRef.current).toBe(input);
  });
});
