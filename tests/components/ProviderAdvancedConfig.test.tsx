import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ComponentProps } from "react";
import { describe, expect, it, vi } from "vitest";
import { ProviderAdvancedConfig } from "@/components/providers/forms/ProviderAdvancedConfig";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
  }),
}));

type Props = ComponentProps<typeof ProviderAdvancedConfig>;

const renderConfig = (overrides: Partial<Props> = {}) => {
  const props: Props = {
    pricingConfig: { enabled: false, pricingModelSource: "inherit" },
    onPricingConfigChange: vi.fn(),
    ...overrides,
  };
  return { props, ...render(<ProviderAdvancedConfig {...props} />) };
};

const sectionToggle = () =>
  screen.getByRole("button", { name: "providerAdvanced.spendLimits" });

describe("ProviderAdvancedConfig spend limits", () => {
  it("is not rendered without the spendLimits props", () => {
    renderConfig();

    expect(screen.getByText("providerAdvanced.pricingConfig")).toBeVisible();
    expect(
      screen.queryByText("providerAdvanced.spendLimits"),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByLabelText("providerAdvanced.spendLimitDaily"),
    ).not.toBeInTheDocument();
  });

  it("is not rendered when only the value is given", () => {
    renderConfig({ spendLimits: { daily: "5", monthly: "" } });

    expect(
      screen.queryByText("providerAdvanced.spendLimits"),
    ).not.toBeInTheDocument();
  });

  it("renders both inputs with the current values and the hint", () => {
    renderConfig({
      spendLimits: { daily: "5", monthly: "100" },
      onSpendLimitsChange: vi.fn(),
    });

    const daily = screen.getByLabelText("providerAdvanced.spendLimitDaily");
    const monthly = screen.getByLabelText("providerAdvanced.spendLimitMonthly");
    expect(daily).toHaveValue("5");
    expect(monthly).toHaveValue("100");
    expect(daily).toHaveAttribute("inputmode", "decimal");
    expect(daily).toHaveAttribute("placeholder", "0.00");
    expect(screen.getByText("providerAdvanced.spendLimitHint")).toBeVisible();
  });

  it("reports each edited field together with the other value", () => {
    const onSpendLimitsChange = vi.fn();
    renderConfig({
      spendLimits: { daily: "5", monthly: "100" },
      onSpendLimitsChange,
    });

    fireEvent.change(
      screen.getByLabelText("providerAdvanced.spendLimitDaily"),
      {
        target: { value: "7.5" },
      },
    );
    expect(onSpendLimitsChange).toHaveBeenLastCalledWith({
      daily: "7.5",
      monthly: "100",
    });

    fireEvent.change(
      screen.getByLabelText("providerAdvanced.spendLimitMonthly"),
      { target: { value: "" } },
    );
    expect(onSpendLimitsChange).toHaveBeenLastCalledWith({
      daily: "5",
      monthly: "",
    });
  });

  it("forwards typed characters to onSpendLimitsChange", async () => {
    const user = userEvent.setup();
    const onSpendLimitsChange = vi.fn();
    renderConfig({
      spendLimits: { daily: "", monthly: "" },
      onSpendLimitsChange,
    });

    await user.click(sectionToggle());
    await user.type(
      screen.getByLabelText("providerAdvanced.spendLimitMonthly"),
      "9",
    );

    expect(onSpendLimitsChange).toHaveBeenCalledWith({
      daily: "",
      monthly: "9",
    });
  });

  it("starts collapsed without limits and toggles open", async () => {
    const user = userEvent.setup();
    renderConfig({
      spendLimits: { daily: "", monthly: "" },
      onSpendLimitsChange: vi.fn(),
    });

    expect(sectionToggle()).toHaveAttribute("aria-expanded", "false");
    await user.click(sectionToggle());
    expect(sectionToggle()).toHaveAttribute("aria-expanded", "true");
  });

  it("starts open when either limit is set", () => {
    renderConfig({
      spendLimits: { daily: "", monthly: "20" },
      onSpendLimitsChange: vi.fn(),
    });

    expect(sectionToggle()).toHaveAttribute("aria-expanded", "true");
  });

  it("opens when limits arrive after mount but never closes on clearing", () => {
    const onSpendLimitsChange = vi.fn();
    const { rerender, props } = renderConfig({
      spendLimits: { daily: "", monthly: "" },
      onSpendLimitsChange,
    });
    expect(sectionToggle()).toHaveAttribute("aria-expanded", "false");

    rerender(
      <ProviderAdvancedConfig
        {...props}
        spendLimits={{ daily: "3", monthly: "" }}
      />,
    );
    expect(sectionToggle()).toHaveAttribute("aria-expanded", "true");

    rerender(
      <ProviderAdvancedConfig
        {...props}
        spendLimits={{ daily: "", monthly: "" }}
      />,
    );
    expect(sectionToggle()).toHaveAttribute("aria-expanded", "true");
  });
});
