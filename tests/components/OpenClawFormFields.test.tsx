import { fireEvent, render, screen } from "@testing-library/react";
import { useState, type ComponentProps } from "react";
import { useForm } from "react-hook-form";
import { describe, expect, it, vi } from "vitest";
import { OpenClawFormFields } from "@/components/providers/forms/OpenClawFormFields";
import { Form } from "@/components/ui/form";
import type { OpenClawModel } from "@/types";

type OpenClawFormFieldsProps = ComponentProps<typeof OpenClawFormFields>;

/** Keeps the models in state, as the provider form does. */
function Harness({
  initialModels,
  onModelsChange,
  showModelErrors,
}: {
  initialModels: OpenClawModel[];
  onModelsChange: (models: OpenClawModel[]) => void;
  showModelErrors?: boolean;
}) {
  const form = useForm();
  const [models, setModels] = useState(initialModels);
  const props: OpenClawFormFieldsProps = {
    baseUrl: "https://api.example.com/v1",
    onBaseUrlChange: vi.fn(),
    apiKey: "sk-test",
    onApiKeyChange: vi.fn(),
    category: "custom",
    shouldShowApiKeyLink: false,
    websiteUrl: "",
    api: "openai-completions",
    onApiChange: vi.fn(),
    models,
    onModelsChange: (next) => {
      onModelsChange(next);
      setModels(next);
    },
    userAgent: false,
    onUserAgentChange: vi.fn(),
    showModelErrors,
  };
  return (
    <Form {...form}>
      <OpenClawFormFields {...props} />
    </Form>
  );
}

const renderFields = (
  initialModels: OpenClawModel[],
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
    onModelsChange.mock.calls.at(-1)?.[0] as OpenClawModel[];
  return { onModelsChange, lastModels };
};

// The test i18n has no resources, so labels fall back to their defaultValue.
const advancedToggles = () =>
  screen.getAllByRole("button", { name: "高级选项" });
const removeButtons = () =>
  screen
    .getAllByRole("button")
    .filter((button) => button.querySelector("svg.lucide-trash-2"));

describe("OpenClawFormFields prices (CCS-256)", () => {
  it("keeps an output-only price as entered instead of adding input: 0", () => {
    const { lastModels } = renderFields([{ id: "m1", name: "M1" }]);
    fireEvent.click(advancedToggles()[0]);

    fireEvent.change(screen.getByPlaceholderText("15"), {
      target: { value: "5" },
    });

    expect(lastModels()[0].cost).toEqual({ output: 5 });
  });

  it("removes the cost when both prices are cleared", () => {
    const { lastModels } = renderFields([
      { id: "m1", name: "M1", cost: { input: 3, output: 15 } },
    ]);
    fireEvent.click(advancedToggles()[0]);

    fireEvent.change(screen.getByPlaceholderText("3"), {
      target: { value: "" },
    });
    expect(lastModels()[0].cost).toEqual({ output: 15 });

    fireEvent.change(screen.getByPlaceholderText("15"), {
      target: { value: "" },
    });
    expect(lastModels()[0].cost).toBeUndefined();
    expect(JSON.parse(JSON.stringify(lastModels()[0]))).not.toHaveProperty(
      "cost",
    );
  });

  it("keeps cache prices and flags the missing price once errors show", () => {
    renderFields(
      [{ id: "m1", name: "M1", cost: { output: 15, cacheRead: 0.3 } as never }],
      true,
    );
    fireEvent.click(advancedToggles()[0]);

    expect(screen.getByText("openclaw.costIncomplete")).toBeInTheDocument();
    expect(screen.getByPlaceholderText("3")).toHaveAttribute(
      "aria-invalid",
      "true",
    );
    expect(screen.getByPlaceholderText("15")).not.toHaveAttribute(
      "aria-invalid",
    );
    expect(screen.getByPlaceholderText("0.3")).toHaveValue(0.3);
  });
});

describe("OpenClawFormFields model rows (CCS-256)", () => {
  it("keeps the same model expanded after deleting a row above it", () => {
    const { lastModels } = renderFields([
      { id: "m1", name: "M1" },
      { id: "m2", name: "M2", contextWindow: 64000 },
    ]);
    fireEvent.click(advancedToggles()[1]);
    expect(screen.getByDisplayValue("64000")).toBeInTheDocument();

    fireEvent.click(removeButtons()[0]);

    expect(lastModels().map((model) => model.id)).toEqual(["m2"]);
    expect(screen.getByDisplayValue("m2")).toBeInTheDocument();
    expect(screen.getByDisplayValue("64000")).toBeInTheDocument();
  });

  it("does not expand the next model when the expanded row is deleted", () => {
    renderFields([
      { id: "m1", name: "M1", contextWindow: 32000 },
      { id: "m2", name: "M2", contextWindow: 64000 },
    ]);
    fireEvent.click(advancedToggles()[0]);

    fireEvent.click(removeButtons()[0]);

    expect(screen.getByDisplayValue("m2")).toBeInTheDocument();
    expect(screen.queryByDisplayValue("64000")).not.toBeInTheDocument();
  });

  it("marks blank and duplicate ids once errors show", () => {
    renderFields(
      [
        { id: " ", name: "Blank" },
        { id: "dup", name: "First" },
        { id: " dup ", name: "Second" },
        { id: "ok", name: "Fine" },
      ],
      true,
    );

    const ids = screen.getAllByPlaceholderText("claude-3-sonnet");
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

  it("shows no row errors before a save was attempted", () => {
    renderFields([
      { id: "", name: "Blank", cost: { output: 1 } as never },
      { id: "dup", name: "A" },
      { id: "dup", name: "B" },
    ]);

    expect(screen.queryByText(/providerForm\.modelId/)).not.toBeInTheDocument();
    expect(
      screen.queryByText("openclaw.costIncomplete"),
    ).not.toBeInTheDocument();
  });
});
