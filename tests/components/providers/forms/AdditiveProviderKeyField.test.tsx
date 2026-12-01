import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import {
  AdditiveProviderKeyField,
  type AdditiveKeyApp,
} from "@/components/providers/forms/AdditiveProviderKeyField";
import {
  defaultSettingsConfigFor,
  forApp,
} from "@/components/providers/forms/adapters/perApp";
import {
  CLAUDE_DEFAULT_CONFIG,
  CODEX_DEFAULT_CONFIG,
} from "@/components/providers/forms/helpers/opencodeFormUtils";
import { HERMES_DEFAULT_CONFIG } from "@/components/providers/forms/hooks/useHermesFormState";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

const PREFIX: Record<AdditiveKeyApp, string> = {
  opencode: "opencode",
  openclaw: "openclaw",
  hermes: "hermes.form",
};

const renderField = (
  app: AdditiveKeyApp,
  props: Partial<Parameters<typeof AdditiveProviderKeyField>[0]> = {},
) => {
  const onChange = vi.fn();
  render(
    <AdditiveProviderKeyField
      app={app}
      value=""
      onChange={onChange}
      existingKeys={["taken"]}
      locked={false}
      lockStateLoading={false}
      {...props}
    />,
  );
  return { onChange, input: screen.getByRole("textbox") };
};

describe("AdditiveProviderKeyField (REF-19)", () => {
  for (const app of Object.keys(PREFIX) as AdditiveKeyApp[]) {
    const p = PREFIX[app];

    it(`${app}: sanitises input and shows the hint`, () => {
      const { onChange, input } = renderField(app);
      expect(input).toHaveAttribute("id", `${app}-key`);
      fireEvent.change(input, { target: { value: "My_Key 1" } });
      expect(onChange).toHaveBeenCalledWith("mykey1");
      expect(screen.getByText(`${p}.providerKeyHint`)).toBeInTheDocument();
    });

    it(`${app}: flags duplicates unless the key is locked`, () => {
      renderField(app, { value: "taken" });
      expect(screen.getByText(`${p}.providerKeyDuplicate`)).toBeInTheDocument();
      expect(screen.getByRole("textbox").className).toContain(
        "border-destructive",
      );
    });

    it(`${app}: locked keys are disabled and not duplicates`, () => {
      renderField(app, { value: "taken", locked: true });
      expect(screen.getByRole("textbox")).toBeDisabled();
      expect(
        screen.queryByText(`${p}.providerKeyDuplicate`),
      ).not.toBeInTheDocument();
      expect(
        screen.getByText(`${p}.providerKeyLockedHint`),
      ).toBeInTheDocument();
    });

    it(`${app}: flags an invalid format`, () => {
      renderField(app, { value: "-bad-" });
      expect(screen.getByText(`${p}.providerKeyInvalid`)).toBeInTheDocument();
      expect(
        screen.queryByText(`${p}.providerKeyHint`),
      ).not.toBeInTheDocument();
    });
  }

  it("disables the input while the lock state loads", () => {
    renderField("opencode", { lockStateLoading: true });
    expect(screen.getByRole("textbox")).toBeDisabled();
  });
});

describe("per-app lookups (REF-19)", () => {
  it("forApp uses the app's own entry, even when it is empty", () => {
    expect(forApp("codex", { codex: "", gemini: "g" }, "base")).toBe("");
    expect(forApp("gemini", { codex: "", gemini: "g" }, "base")).toBe("g");
    expect(forApp("claude", { codex: "", gemini: "g" }, "base")).toBe("base");
  });

  it("default settings config matches the old chain", () => {
    expect(defaultSettingsConfigFor("codex")).toBe(CODEX_DEFAULT_CONFIG);
    expect(defaultSettingsConfigFor("hermes")).toBe(HERMES_DEFAULT_CONFIG);
    expect(defaultSettingsConfigFor("claude")).toBe(CLAUDE_DEFAULT_CONFIG);
    expect(defaultSettingsConfigFor("grokbuild")).toBe(CLAUDE_DEFAULT_CONFIG);
  });
});
