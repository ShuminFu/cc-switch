import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState, type ComponentProps, type PropsWithChildren } from "react";
import { useForm } from "react-hook-form";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { OpenClawFormFields } from "@/components/providers/forms/OpenClawFormFields";
import { Form } from "@/components/ui/form";

const modelFetchMock = vi.hoisted(() => ({
  fetchModelsForConfig: vi.fn(),
  showFetchModelsError: vi.fn(),
}));
vi.mock("@/lib/api/model-fetch", () => modelFetchMock);

const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  info: vi.fn(),
  error: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMock }));

type Props = ComponentProps<typeof OpenClawFormFields>;

const FormShell = ({ children }: PropsWithChildren) => {
  const form = useForm();
  return <Form {...form}>{children}</Form>;
};

function renderOpenClaw(overrides: Partial<Props> = {}) {
  const props: Props = {
    baseUrl: "https://api.example.com/v1",
    onBaseUrlChange: vi.fn(),
    apiKey: "sk-test",
    onApiKeyChange: vi.fn(),
    category: "custom",
    shouldShowApiKeyLink: false,
    websiteUrl: "",
    api: "openai-completions",
    onApiChange: vi.fn(),
    models: [
      { id: "claude-opus", name: "Opus", input: ["text"] },
      { id: "claude-haiku", name: "Haiku" },
    ],
    onModelsChange: vi.fn(),
    userAgent: true,
    onUserAgentChange: vi.fn(),
    ...overrides,
  };
  const view = render(
    <FormShell>
      <OpenClawFormFields {...props} />
    </FormShell>,
  );
  return { props, ...view };
}

const lastModels = (props: Props) =>
  (props.onModelsChange as ReturnType<typeof vi.fn>).mock.lastCall?.[0];

const openAdvanced = (index = 0) =>
  fireEvent.click(screen.getAllByText("openclaw.advancedOptions")[index]);

beforeEach(() => {
  modelFetchMock.fetchModelsForConfig.mockReset();
  modelFetchMock.showFetchModelsError.mockReset();
  toastMock.success.mockReset();
  toastMock.info.mockReset();
});

describe("OpenClawFormFields", () => {
  it("forwards base URL and User-Agent changes", () => {
    const { props } = renderOpenClaw();

    fireEvent.change(document.getElementById("openclaw-baseurl")!, {
      target: { value: "https://relay/v1" },
    });
    expect(props.onBaseUrlChange).toHaveBeenCalledWith("https://relay/v1");

    fireEvent.click(screen.getByRole("switch"));
    expect(props.onUserAgentChange).toHaveBeenCalledWith(false);
  });

  it("labels the primary and fallback models", () => {
    renderOpenClaw();
    expect(screen.getByText("openclaw.primaryModel")).toBeInTheDocument();
    expect(screen.getAllByText("openclaw.fallbackModel")).toHaveLength(1);
  });

  it("adds a text-input model and removes models", () => {
    const { props } = renderOpenClaw();

    fireEvent.click(screen.getByText("openclaw.addModel"));
    expect(lastModels(props)).toEqual([
      ...props.models,
      {
        id: "",
        name: "",
        contextWindow: undefined,
        maxTokens: undefined,
        cost: undefined,
        input: ["text"],
      },
    ]);

    fireEvent.click(screen.getAllByRole("button", { name: "a11y.delete" })[1]);
    expect(lastModels(props)).toEqual([props.models[0]]);
  });

  it("removing row 1 keeps row 2's advanced panel open (REF-25)", () => {
    const Stateful = () => {
      const [models, setModels] = useState<Props["models"]>([
        { id: "first", name: "First" },
        { id: "second", name: "Second" },
        { id: "third", name: "Third" },
      ]);
      return (
        <FormShell>
          <OpenClawFormFields
            baseUrl="https://api.example.com/v1"
            onBaseUrlChange={vi.fn()}
            apiKey="sk"
            onApiKeyChange={vi.fn()}
            category="custom"
            shouldShowApiKeyLink={false}
            websiteUrl=""
            api="openai-completions"
            onApiChange={vi.fn()}
            models={models}
            onModelsChange={setModels}
            userAgent={false}
            onUserAgentChange={vi.fn()}
          />
        </FormShell>
      );
    };
    render(<Stateful />);
    openAdvanced(1);
    expect(screen.getAllByPlaceholderText("200000")).toHaveLength(1);

    fireEvent.click(screen.getAllByRole("button", { name: "a11y.delete" })[0]);

    expect(screen.queryByDisplayValue("First")).not.toBeInTheDocument();
    // "Second" is now row 1 and its panel is still the only open one.
    const panels = screen.getAllByPlaceholderText("200000");
    expect(panels).toHaveLength(1);
    const secondRow = screen.getByDisplayValue("Second").closest(".rounded-lg");
    expect(secondRow).toContainElement(panels[0]);
  });

  it("edits the model name", () => {
    const { props } = renderOpenClaw();
    fireEvent.change(screen.getByDisplayValue("Haiku"), {
      target: { value: "Haiku 4.5" },
    });
    expect(lastModels(props)[1]).toEqual({
      id: "claude-haiku",
      name: "Haiku 4.5",
    });
  });

  it("toggles reasoning and input types in the advanced options", () => {
    const { props } = renderOpenClaw({
      models: [{ id: "m", name: "M", input: ["text"] }],
    });
    openAdvanced();

    fireEvent.click(screen.getAllByRole("switch")[1]);
    expect(lastModels(props)).toEqual([
      { id: "m", name: "M", input: ["text"], reasoning: true },
    ]);

    const [textBox, imageBox] = screen.getAllByRole("checkbox");
    fireEvent.click(imageBox);
    expect(lastModels(props)).toEqual([
      { id: "m", name: "M", input: ["text", "image"] },
    ]);
    fireEvent.click(textBox);
    expect(lastModels(props)).toEqual([{ id: "m", name: "M", input: [] }]);
  });

  it("parses token limits and costs", () => {
    const { props } = renderOpenClaw({ models: [{ id: "m", name: "M" }] });
    openAdvanced();

    fireEvent.change(screen.getByPlaceholderText("200000"), {
      target: { value: "400000" },
    });
    expect(lastModels(props)).toEqual([
      { id: "m", name: "M", contextWindow: 400000 },
    ]);

    fireEvent.change(screen.getByPlaceholderText("32000"), {
      target: { value: "64000" },
    });
    expect(lastModels(props)).toEqual([
      { id: "m", name: "M", maxTokens: 64000 },
    ]);

    fireEvent.change(screen.getByPlaceholderText("15"), {
      target: { value: "7.5" },
    });
    expect(lastModels(props)).toEqual([
      { id: "m", name: "M", cost: { input: 0, output: 7.5 } },
    ]);

    fireEvent.change(screen.getByPlaceholderText("3.75"), {
      target: { value: "3.75" },
    });
    expect(lastModels(props)).toEqual([
      { id: "m", name: "M", cost: { input: 0, output: 0, cacheWrite: 3.75 } },
    ]);
  });

  it("requires an endpoint and key before fetching models", () => {
    renderOpenClaw({ baseUrl: "" });
    fireEvent.click(screen.getByText("providerForm.fetchModels"));
    expect(modelFetchMock.showFetchModelsError).toHaveBeenCalledWith(
      null,
      expect.any(Function),
      { hasApiKey: true, hasBaseUrl: false },
    );
  });

  it("offers fetched models next to each model id", async () => {
    modelFetchMock.fetchModelsForConfig.mockResolvedValue([
      { id: "a", ownedBy: "x" },
      { id: "b" },
    ]);
    renderOpenClaw();
    fireEvent.click(screen.getByText("providerForm.fetchModels"));

    await waitFor(() => expect(toastMock.success).toHaveBeenCalled());
    expect(
      screen.getAllByRole("button", { name: "a11y.selectModel" }),
    ).toHaveLength(2);
  });

  it("reports fetch failures", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    modelFetchMock.fetchModelsForConfig.mockRejectedValue(new Error("401"));
    renderOpenClaw();
    fireEvent.click(screen.getByText("providerForm.fetchModels"));
    await waitFor(() =>
      expect(modelFetchMock.showFetchModelsError).toHaveBeenCalledWith(
        expect.any(Error),
        expect.any(Function),
      ),
    );
    warn.mockRestore();
  });
});
