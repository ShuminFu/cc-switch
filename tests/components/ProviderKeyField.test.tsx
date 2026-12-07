import { fireEvent, render, screen } from "@testing-library/react";
import type { ComponentProps } from "react";
import { describe, expect, it, vi } from "vitest";
import { ProviderKeyField } from "@/components/providers/forms/ProviderKeyField";

// Render "key" or "key|defaultValue" so the i18n key and its defaultValue
// are both pinned by the assertions below.
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: { defaultValue?: string }) =>
      options?.defaultValue !== undefined
        ? `${key}|${options.defaultValue}`
        : key,
  }),
}));

type Props = ComponentProps<typeof ProviderKeyField>;

const renderField = (overrides: Partial<Props> = {}) => {
  const props: Props = {
    app: "opencode",
    value: "",
    onChange: vi.fn(),
    existingKeys: [],
    isLocked: false,
    isLockStateLoading: false,
    ...overrides,
  };
  return { props, ...render(<ProviderKeyField {...props} />) };
};

const ADDITIVE_LOCKED_DEFAULT =
  "该供应商已添加到应用配置中，供应商标识不可修改";

const EXPECTED = {
  opencode: {
    label: "opencode.providerKey",
    placeholder: "opencode.providerKeyPlaceholder",
    duplicate: "opencode.providerKeyDuplicate",
    invalid: "opencode.providerKeyInvalid",
    hint: "opencode.providerKeyHint",
    lockedHint: `opencode.providerKeyLockedHint|${ADDITIVE_LOCKED_DEFAULT}`,
  },
  openclaw: {
    label: "openclaw.providerKey",
    placeholder: "openclaw.providerKeyPlaceholder",
    duplicate: "openclaw.providerKeyDuplicate",
    invalid: "openclaw.providerKeyInvalid",
    hint: "openclaw.providerKeyHint",
    lockedHint: `openclaw.providerKeyLockedHint|${ADDITIVE_LOCKED_DEFAULT}`,
  },
  hermes: {
    label: "hermes.form.providerKey|Provider Key",
    placeholder: "hermes.form.providerKeyPlaceholder|my-provider",
    duplicate: "hermes.form.providerKeyDuplicate",
    invalid: "hermes.form.providerKeyInvalid",
    hint: "hermes.form.providerKeyHint|Lowercase letters, numbers, and hyphens only. Used as the provider name in config.yaml.",
    lockedHint:
      "hermes.form.providerKeyLockedHint|This provider is in Hermes config; key is locked.",
  },
} as const;

describe("ProviderKeyField", () => {
  describe.each(["opencode", "openclaw", "hermes"] as const)("%s", (app) => {
    const expected = EXPECTED[app];

    it("renders label, required star, input id and hint", () => {
      renderField({ app, value: "my-provider" });

      const input = screen.getByLabelText(`${expected.label}*`);
      expect(input).toHaveAttribute("id", `${app}-key`);
      expect(input).toHaveAttribute("placeholder", expected.placeholder);
      expect(input).toHaveValue("my-provider");
      expect(input).toBeEnabled();
      expect(input).not.toHaveClass("border-destructive");
      expect(screen.getByText("*")).toHaveClass("text-destructive");
      expect(screen.getByText(expected.hint)).toHaveClass(
        "text-muted-foreground",
      );
      expect(screen.queryByText(expected.invalid)).not.toBeInTheDocument();
      expect(screen.queryByText(expected.duplicate)).not.toBeInTheDocument();
    });

    it("shows the hint for an empty key", () => {
      renderField({ app, value: "" });

      expect(screen.getByText(expected.hint)).toBeInTheDocument();
      expect(screen.queryByText(expected.invalid)).not.toBeInTheDocument();
    });

    it("flags a malformed key", () => {
      renderField({ app, value: "bad-" });

      expect(screen.getByText(expected.invalid)).toHaveClass(
        "text-destructive",
      );
      expect(screen.getByRole("textbox")).toHaveClass("border-destructive");
      expect(screen.queryByText(expected.hint)).not.toBeInTheDocument();
    });

    it("flags a duplicate key while editable", () => {
      renderField({ app, value: "taken", existingKeys: ["taken"] });

      expect(screen.getByText(expected.duplicate)).toHaveClass(
        "text-destructive",
      );
      expect(screen.getByRole("textbox")).toHaveClass("border-destructive");
      expect(screen.queryByText(expected.hint)).not.toBeInTheDocument();
    });

    it("shows the locked hint and disables the input when locked", () => {
      renderField({
        app,
        value: "taken",
        existingKeys: ["taken"],
        isLocked: true,
      });

      const input = screen.getByRole("textbox");
      expect(input).toBeDisabled();
      expect(input).not.toHaveClass("border-destructive");
      expect(screen.getByText(expected.lockedHint)).toBeInTheDocument();
      expect(screen.queryByText(expected.duplicate)).not.toBeInTheDocument();
    });

    it("disables the input while the lock state is loading", () => {
      renderField({ app, value: "fresh", isLockStateLoading: true });

      expect(screen.getByRole("textbox")).toBeDisabled();
      expect(screen.getByText(expected.hint)).toBeInTheDocument();
    });

    it("sanitizes typed input before reporting it", () => {
      const { props } = renderField({ app, value: "" });

      fireEvent.change(screen.getByRole("textbox"), {
        target: { value: "My_Provider 01" },
      });

      expect(props.onChange).toHaveBeenCalledWith("myprovider01");
    });
  });
});
