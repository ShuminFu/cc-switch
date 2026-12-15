import { fireEvent, render, screen } from "@testing-library/react";
import { useState, type ComponentProps } from "react";
import { useForm } from "react-hook-form";
import { describe, expect, it, vi } from "vitest";
import { HermesFormFields } from "@/components/providers/forms/HermesFormFields";
import { Form } from "@/components/ui/form";
import type { HermesModel } from "@/config/hermesProviderPresets";

type HermesFormFieldsProps = ComponentProps<typeof HermesFormFields>;

/** Keeps the models in state, as the provider form does. */
function Harness({
  initialModels,
  onModelsChange,
  showModelErrors,
}: {
  initialModels: HermesModel[];
  onModelsChange: (models: HermesModel[]) => void;
  showModelErrors?: boolean;
}) {
  const form = useForm();
  const [models, setModels] = useState(initialModels);
  const props: HermesFormFieldsProps = {
    baseUrl: "https://api.example.com/v1",
    onBaseUrlChange: vi.fn(),
    apiKey: "sk-test",
    onApiKeyChange: vi.fn(),
    category: "custom",
    shouldShowApiKeyLink: false,
    websiteUrl: "",
    apiMode: "chat_completions",
    onApiModeChange: vi.fn(),
    models,
    onModelsChange: (next) => {
      onModelsChange(next);
      setModels(next);
    },
    rateLimitDelay: undefined,
    onRateLimitDelayChange: vi.fn(),
    showModelErrors,
  };
  return (
    <Form {...form}>
      <HermesFormFields {...props} />
    </Form>
  );
}

const renderFields = (
  initialModels: HermesModel[],
  showModelErrors?: boolean,
) => {
  const onModelsChange = vi.fn();
  render(
    <Harness
      initialModels={initialModels}
      onModelsChange={onModelsChange}
      showModelErrors={showModelErrors}
    />,
  );
  const lastModels = () =>
    onModelsChange.mock.calls.at(-1)?.[0] as HermesModel[];
  return { lastModels };
};

const modelAdvancedToggles = () =>
  screen.getAllByRole("button", { name: "hermes.form.advancedOptions" });
const removeButtons = () =>
  screen
    .getAllByRole("button")
    .filter((button) => button.querySelector("svg.lucide-trash-2"));
// The test i18n has no resources, so the placeholder is its defaultValue.
const idInputs = () =>
  screen.getAllByPlaceholderText("anthropic/claude-opus-4-8");

describe("HermesFormFields model rows (CCS-256)", () => {
  it("keeps the same model expanded after deleting a row above it", () => {
    const { lastModels } = renderFields([
      { id: "m1", context_length: 32000 },
      { id: "m2", context_length: 64000 },
    ]);
    fireEvent.click(modelAdvancedToggles()[1]);
    expect(screen.getByDisplayValue("64000")).toBeInTheDocument();
    expect(screen.queryByDisplayValue("32000")).not.toBeInTheDocument();

    fireEvent.click(removeButtons()[0]);

    expect(lastModels().map((model) => model.id)).toEqual(["m2"]);
    expect(screen.getByDisplayValue("m2")).toBeInTheDocument();
    expect(screen.getByDisplayValue("64000")).toBeInTheDocument();
  });

  it("does not expand the next model when the expanded row is deleted", () => {
    renderFields([
      { id: "m1", context_length: 32000 },
      { id: "m2", context_length: 64000 },
    ]);
    fireEvent.click(modelAdvancedToggles()[0]);

    fireEvent.click(removeButtons()[0]);

    expect(screen.getByDisplayValue("m2")).toBeInTheDocument();
    expect(screen.queryByDisplayValue("64000")).not.toBeInTheDocument();
  });

  it("marks blank and duplicate ids once errors show", () => {
    renderFields(
      [{ id: "" }, { id: "anthropic/x" }, { id: "anthropic/x " }, { id: "ok" }],
      true,
    );

    const ids = idInputs();
    expect(ids.map((input) => input.getAttribute("aria-invalid"))).toEqual([
      "true",
      "true",
      "true",
      null,
    ]);
    expect(ids[0]).toHaveAccessibleDescription("providerForm.modelIdRequired");
    expect(ids[1]).toHaveAccessibleDescription("providerForm.modelIdDuplicate");
    expect(ids[2]).toHaveAccessibleDescription("providerForm.modelIdDuplicate");
  });

  it("clears a row error as soon as the id is fixed", () => {
    renderFields([{ id: "a" }, { id: "a" }], true);
    expect(screen.getAllByText("providerForm.modelIdDuplicate")).toHaveLength(
      2,
    );

    fireEvent.change(idInputs()[1], { target: { value: "b" } });

    expect(
      screen.queryByText("providerForm.modelIdDuplicate"),
    ).not.toBeInTheDocument();
  });

  it("shows no row errors before a save was attempted", () => {
    renderFields([{ id: "" }, { id: "a" }, { id: "a" }]);

    expect(screen.queryByText(/providerForm\.modelId/)).not.toBeInTheDocument();
    expect(idInputs()[0]).not.toHaveAttribute("aria-invalid");
  });
});
