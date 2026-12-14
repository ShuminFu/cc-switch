import { act, fireEvent, render, screen } from "@testing-library/react";
import i18n from "i18next";
import { useForm } from "react-hook-form";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Form } from "@/components/ui/form";
import { ProviderPresetSelector } from "@/components/providers/forms/ProviderPresetSelector";
import { UniversalProviderFormModal } from "@/components/universal/UniversalProviderFormModal";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { universalProviderPresets } from "@/config/universalProviderPresets";
import en from "@/i18n/locales/en.json";

vi.mock("@/components/JsonEditor", () => ({ default: () => null }));

describe("preset localization with language=en (CCS-170)", () => {
  beforeEach(async () => {
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
  });

  afterEach(async () => {
    await i18n.changeLanguage("zh");
  });

  it("the Gemini preset grid shows exactly one Custom entry", () => {
    const entries = geminiProviderPresets.map((preset, index) => ({
      id: `gemini-${index}`,
      preset,
    }));
    const Wrapper = () => {
      const form = useForm();
      return (
        <Form {...form}>
          <ProviderPresetSelector
            selectedPresetId="custom"
            presetEntries={entries}
            presetCategoryLabels={{}}
            onPresetChange={vi.fn()}
          />
        </Form>
      );
    };
    render(<Wrapper />);

    const labels = screen
      .getAllByRole("button")
      .map((button) => button.textContent?.trim() ?? "");
    expect(labels.filter((label) => /custom|自定义/i.test(label))).toEqual([
      en.providerPreset.custom,
    ]);
  });

  it("the custom-gateway universal preset pre-fills an English name and description", () => {
    const customGateway = universalProviderPresets.find(
      (preset) => preset.providerType === "custom_gateway",
    );
    expect(customGateway).toBeDefined();

    render(
      <UniversalProviderFormModal
        isOpen
        onClose={vi.fn()}
        onSave={vi.fn()}
        initialPreset={customGateway}
      />,
    );

    expect(screen.getByDisplayValue("Custom Gateway")).toBeInTheDocument();
    expect(
      screen.getByText(en.universalProvider.presets.customGatewayDescription),
    ).toBeInTheDocument();
    expect(screen.queryByText(/自定义/)).not.toBeInTheDocument();
  });
  it("keeps typed fields when the UI language changes while open (CCS-170 follow-up)", async () => {
    render(
      <UniversalProviderFormModal
        isOpen
        onClose={vi.fn()}
        onSave={vi.fn()}
        initialPreset={universalProviderPresets[0]}
      />,
    );
    const field = (id: string) =>
      document.getElementById(id) as HTMLInputElement;
    fireEvent.change(field("name"), { target: { value: "My Gateway" } });
    fireEvent.change(field("baseUrl"), {
      target: { value: "https://gw.example.com" },
    });
    fireEvent.change(field("apiKey"), { target: { value: "sk-typed" } });

    await act(async () => {
      await i18n.changeLanguage("zh");
    });

    expect(field("name").value).toBe("My Gateway");
    expect(field("baseUrl").value).toBe("https://gw.example.com");
    expect(field("apiKey").value).toBe("sk-typed");
  });
});
