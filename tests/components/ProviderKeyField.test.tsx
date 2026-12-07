import { useState } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import {
  ProviderKeyField,
  type ProviderKeyFieldProps,
} from "@/components/providers/forms/ProviderKeyField";

const i18n = {
  label: "Provider Key",
  placeholder: "my-provider",
  hint: "key-hint",
  lockedHint: "key-locked-hint",
  invalid: "key-invalid",
  duplicate: "key-duplicate",
};

function renderField(overrides: Partial<ProviderKeyFieldProps> = {}) {
  const props: ProviderKeyFieldProps = {
    id: "opencode-key",
    value: "",
    onChange: vi.fn(),
    i18n,
    existingKeys: ["taken"],
    locked: false,
    lockLoading: false,
    ...overrides,
  };
  render(<ProviderKeyField {...props} />);
  return {
    props,
    input: screen.getByLabelText(/Provider Key/) as HTMLInputElement,
  };
}

describe("ProviderKeyField", () => {
  it("lowercases and strips invalid chars", () => {
    const onChange = vi.fn();
    const { input } = renderField({ onChange });
    fireEvent.change(input, { target: { value: "My Key_1!" } });
    expect(onChange).toHaveBeenCalledWith("mykey1");
  });

  it("keeps the input controlled through the sanitizer", () => {
    function Harness() {
      const [value, setValue] = useState("");
      return (
        <ProviderKeyField
          id="hermes-key"
          value={value}
          onChange={setValue}
          i18n={i18n}
          existingKeys={[]}
          locked={false}
          lockLoading={false}
        />
      );
    }
    render(<Harness />);
    const input = screen.getByLabelText(/Provider Key/) as HTMLInputElement;
    expect(input.id).toBe("hermes-key");
    fireEvent.change(input, { target: { value: "ABC-def" } });
    expect(input.value).toBe("abc-def");
  });

  it("shows duplicate message when not locked", () => {
    const { input } = renderField({ value: "taken" });
    expect(screen.getByText("key-duplicate")).toBeInTheDocument();
    expect(screen.queryByText("key-hint")).not.toBeInTheDocument();
    expect(input.className).toContain("border-destructive");
  });

  it("shows invalid and duplicate together", () => {
    renderField({ value: "a--b", existingKeys: ["a--b"] });
    expect(screen.getByText("key-duplicate")).toBeInTheDocument();
    expect(screen.getByText("key-invalid")).toBeInTheDocument();
    expect(screen.queryByText("key-hint")).not.toBeInTheDocument();
  });

  it("shows invalid alone for a malformed key", () => {
    renderField({ value: "bad-" });
    expect(screen.getByText("key-invalid")).toBeInTheDocument();
    expect(screen.queryByText("key-duplicate")).not.toBeInTheDocument();
  });

  it("shows locked hint and is disabled when locked", () => {
    const { input } = renderField({ value: "taken", locked: true });
    expect(input).toBeDisabled();
    expect(screen.getByText("key-locked-hint")).toBeInTheDocument();
    expect(screen.queryByText("key-duplicate")).not.toBeInTheDocument();
    expect(input.className).not.toContain("border-destructive");
  });

  it("disabled while lock state loading", () => {
    const { input } = renderField({ value: "mine", lockLoading: true });
    expect(input).toBeDisabled();
    expect(screen.getByText("key-hint")).toBeInTheDocument();
  });

  it("empty value shows hint", () => {
    const { input } = renderField({ value: "" });
    expect(screen.getByText("key-hint")).toBeInTheDocument();
    expect(screen.queryByText("key-invalid")).not.toBeInTheDocument();
    expect(screen.queryByText("key-duplicate")).not.toBeInTheDocument();
    expect(input).not.toBeDisabled();
    expect(input.placeholder).toBe("my-provider");
    expect(screen.getByText("*")).toBeInTheDocument();
  });
});
