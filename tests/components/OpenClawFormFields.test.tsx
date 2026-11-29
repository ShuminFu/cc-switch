import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ComponentProps, PropsWithChildren } from "react";
import { useForm } from "react-hook-form";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { OpenClawFormFields } from "@/components/providers/forms/OpenClawFormFields";
import { Form } from "@/components/ui/form";
import type { OpenClawModel } from "@/types";

const modelFetch = vi.hoisted(() => ({
  fetchModelsForConfig: vi.fn(),
  showFetchModelsError: vi.fn(),
}));
const toastSuccess = vi.fn();

vi.mock("@/lib/api/model-fetch", () => modelFetch);
vi.mock("@/components/ui/select", () => import("../utils/nativeSelectMock"));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));
vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    info: vi.fn(),
    error: vi.fn(),
  },
}));

type Props = ComponentProps<typeof OpenClawFormFields>;

const FormShell = ({ children }: PropsWithChildren) => {
  const form = useForm();
  return <Form {...form}>{children}</Form>;
};

const models: OpenClawModel[] = [
  { id: "claude-sonnet", name: "Sonnet", input: ["text"] },
  { id: "claude-haiku", name: "Haiku", input: ["text"] },
];

function renderFields(overrides: Partial<Props> = {}) {
  const props: Props = {
    baseUrl: "https://claw.example",
    onBaseUrlChange: vi.fn(),
    apiKey: "sk-claw",
    onApiKeyChange: vi.fn(),
    category: "third_party",
    shouldShowApiKeyLink: false,
    websiteUrl: "",
    api: "anthropic-messages",
    onApiChange: vi.fn(),
    models,
    onModelsChange: vi.fn(),
    userAgent: false,
    onUserAgentChange: vi.fn(),
    ...overrides,
  };
  render(
    <FormShell>
      <OpenClawFormFields {...props} />
    </FormShell>,
  );
  return props;
}

describe("OpenClawFormFields", () => {
  beforeEach(() => {
    modelFetch.fetchModelsForConfig.mockReset();
    modelFetch.showFetchModelsError.mockReset();
  });

  it("edits the protocol, base URL and user agent flag", async () => {
    const user = userEvent.setup();
    const props = renderFields();

    await user.selectOptions(
      screen.getByDisplayValue("Anthropic Messages"),
      "openai-responses",
    );
    expect(props.onApiChange).toHaveBeenCalledWith("openai-responses");

    fireEvent.change(screen.getByLabelText("openclaw.baseUrl"), {
      target: { value: "https://other.example" },
    });
    expect(props.onBaseUrlChange).toHaveBeenCalledWith("https://other.example");

    await user.click(screen.getByRole("switch"));
    expect(props.onUserAgentChange).toHaveBeenCalledWith(true);
  });

  it("shows the empty state and adds a model with text input", async () => {
    const user = userEvent.setup();
    const props = renderFields({ models: [] });
    expect(screen.getByText("openclaw.noModels")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: /openclaw.addModel/ }));
    expect(props.onModelsChange).toHaveBeenCalledWith([
      {
        id: "",
        name: "",
        contextWindow: undefined,
        maxTokens: undefined,
        cost: undefined,
        input: ["text"],
      },
    ]);
  });

  it("labels the first model as primary and edits or removes models", async () => {
    const user = userEvent.setup();
    const props = renderFields();
    expect(screen.getByText("openclaw.primaryModel")).toBeInTheDocument();
    expect(screen.getByText("openclaw.fallbackModel")).toBeInTheDocument();

    fireEvent.change(screen.getByDisplayValue("claude-haiku"), {
      target: { value: "claude-opus" },
    });
    expect(props.onModelsChange).toHaveBeenLastCalledWith([
      models[0],
      { ...models[1], id: "claude-opus" },
    ]);

    await user.click(
      screen.getAllByRole("button", { name: "common.delete" })[0],
    );
    expect(props.onModelsChange).toHaveBeenLastCalledWith([models[1]]);
  });

  it("edits advanced model limits and costs", async () => {
    const user = userEvent.setup();
    const props = renderFields({ models: [models[0]] });

    await user.click(
      screen.getByRole("button", { name: /openclaw.advancedOptions/ }),
    );
    fireEvent.change(screen.getByPlaceholderText("200000"), {
      target: { value: "1000000" },
    });
    expect(props.onModelsChange).toHaveBeenLastCalledWith([
      { ...models[0], contextWindow: 1000000 },
    ]);

    fireEvent.change(screen.getByPlaceholderText("3"), {
      target: { value: "3.5" },
    });
    expect(props.onModelsChange).toHaveBeenLastCalledWith([
      { ...models[0], cost: { input: 3.5, output: 0 } },
    ]);
  });

  it("fetches models for the configured endpoint", async () => {
    modelFetch.fetchModelsForConfig.mockResolvedValue([
      { id: "claude-sonnet", ownedBy: "anthropic" },
    ]);
    renderFields();

    fireEvent.click(
      screen.getByRole("button", { name: /providerForm.fetchModels/ }),
    );

    await waitFor(() =>
      expect(modelFetch.fetchModelsForConfig).toHaveBeenCalledWith(
        "https://claw.example",
        "sk-claw",
      ),
    );
    await waitFor(() =>
      expect(toastSuccess).toHaveBeenCalledWith(
        "providerForm.fetchModelsSuccess",
      ),
    );
  });
});
