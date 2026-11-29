import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ComponentProps, PropsWithChildren } from "react";
import { useForm } from "react-hook-form";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { HermesFormFields } from "@/components/providers/forms/HermesFormFields";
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

type Props = ComponentProps<typeof HermesFormFields>;

const FormShell = ({ children }: PropsWithChildren) => {
  const form = useForm();
  return <Form {...form}>{children}</Form>;
};

function renderHermes(overrides: Partial<Props> = {}) {
  const props: Props = {
    baseUrl: "https://api.example.com/v1",
    onBaseUrlChange: vi.fn(),
    apiKey: "sk-test",
    onApiKeyChange: vi.fn(),
    category: "custom",
    shouldShowApiKeyLink: false,
    websiteUrl: "",
    apiMode: "chat_completions",
    onApiModeChange: vi.fn(),
    models: [{ id: "gpt-5", name: "GPT 5" }, { id: "gpt-5-mini" }],
    onModelsChange: vi.fn(),
    rateLimitDelay: undefined,
    onRateLimitDelayChange: vi.fn(),
    ...overrides,
  };
  const view = render(
    <FormShell>
      <HermesFormFields {...props} />
    </FormShell>,
  );
  return { props, ...view };
}

const baseUrlInput = () =>
  document.getElementById("hermes-baseurl") as HTMLInputElement;

beforeEach(() => {
  modelFetchMock.fetchModelsForConfig.mockReset();
  modelFetchMock.showFetchModelsError.mockReset();
  toastMock.success.mockReset();
  toastMock.info.mockReset();
});

describe("HermesFormFields base URL", () => {
  it.each([
    ["", "hermes.form.baseUrlRequired"],
    ["not a url", "hermes.form.baseUrlInvalid"],
    ["ftp://files.example.com", "hermes.form.baseUrlScheme"],
  ])("flags %j after blur", (url, message) => {
    renderHermes({ baseUrl: url });
    expect(screen.queryByText(message)).not.toBeInTheDocument();

    fireEvent.blur(baseUrlInput());

    expect(screen.getByText(message)).toBeInTheDocument();
    expect(baseUrlInput()).toHaveAttribute("aria-invalid", "true");
  });

  it("accepts URLs with ${VAR} template tokens", () => {
    renderHermes({ baseUrl: "https://${HOST}/v1" });
    fireEvent.blur(baseUrlInput());
    expect(screen.getByText("hermes.form.baseUrlHint")).toBeInTheDocument();
  });

  it("forwards edits", () => {
    const { props } = renderHermes();
    fireEvent.change(baseUrlInput(), { target: { value: "https://x/v1" } });
    expect(props.onBaseUrlChange).toHaveBeenCalledWith("https://x/v1");
  });
});

describe("HermesFormFields models", () => {
  it("marks the first model as primary and the rest as fallbacks", () => {
    renderHermes();
    expect(screen.getByText("hermes.form.primaryModel")).toBeInTheDocument();
    expect(screen.getAllByText("hermes.form.fallbackModel")).toHaveLength(1);
  });

  it("adds, edits and removes models", () => {
    const { props } = renderHermes();

    fireEvent.click(screen.getByText("hermes.form.addModel"));
    expect(props.onModelsChange).toHaveBeenLastCalledWith([
      ...props.models,
      { id: "", name: "", context_length: undefined },
    ]);

    fireEvent.change(screen.getByDisplayValue("gpt-5-mini"), {
      target: { value: "gpt-5-nano" },
    });
    expect(props.onModelsChange).toHaveBeenLastCalledWith([
      props.models[0],
      { id: "gpt-5-nano" },
    ]);

    fireEvent.click(screen.getAllByRole("button", { name: "a11y.delete" })[0]);
    expect(props.onModelsChange).toHaveBeenLastCalledWith([props.models[1]]);
  });

  it("shows the empty state", () => {
    renderHermes({ models: [] });
    expect(screen.getByText("hermes.form.noModels")).toBeInTheDocument();
  });

  it("parses the context length from the model's advanced options", () => {
    const { props } = renderHermes({ models: [{ id: "m" }] });
    fireEvent.click(screen.getByText("hermes.form.advancedOptions"));
    fireEvent.change(screen.getByPlaceholderText("200000"), {
      target: { value: "128000" },
    });
    expect(props.onModelsChange).toHaveBeenLastCalledWith([
      { id: "m", context_length: 128000 },
    ]);
  });

  it("asks for an endpoint and key before fetching models", () => {
    renderHermes({ apiKey: "" });
    fireEvent.click(screen.getByText("providerForm.fetchModels"));
    expect(modelFetchMock.showFetchModelsError).toHaveBeenCalledWith(
      null,
      expect.any(Function),
      { hasApiKey: false, hasBaseUrl: true },
    );
    expect(modelFetchMock.fetchModelsForConfig).not.toHaveBeenCalled();
  });

  it("fetches models with the current endpoint and key", async () => {
    modelFetchMock.fetchModelsForConfig.mockResolvedValue([
      { id: "a", ownedBy: "x" },
    ]);
    renderHermes();
    fireEvent.click(screen.getByText("providerForm.fetchModels"));

    await waitFor(() => expect(toastMock.success).toHaveBeenCalled());
    expect(modelFetchMock.fetchModelsForConfig).toHaveBeenCalledWith(
      "https://api.example.com/v1",
      "sk-test",
    );
    // A model picker appears next to each model id.
    expect(
      screen.getAllByRole("button", { name: "a11y.selectModel" }),
    ).toHaveLength(2);
  });

  it("reports an empty model list", async () => {
    modelFetchMock.fetchModelsForConfig.mockResolvedValue([]);
    renderHermes();
    fireEvent.click(screen.getByText("providerForm.fetchModels"));
    await waitFor(() =>
      expect(toastMock.info).toHaveBeenCalledWith(
        "providerForm.fetchModelsEmpty",
      ),
    );
  });
});

describe("HermesFormFields rate limit delay", () => {
  it("opens the provider advanced section when a delay is set", () => {
    renderHermes({ rateLimitDelay: 1.5 });
    expect(screen.getByDisplayValue("1.5")).toBeInTheDocument();
  });

  it("parses the delay and clears invalid values", () => {
    const { props } = renderHermes({ rateLimitDelay: 1 });
    const input = screen.getByDisplayValue("1");

    fireEvent.change(input, { target: { value: "0.25" } });
    expect(props.onRateLimitDelayChange).toHaveBeenLastCalledWith(0.25);

    fireEvent.change(input, { target: { value: "" } });
    expect(props.onRateLimitDelayChange).toHaveBeenLastCalledWith(undefined);

    fireEvent.change(input, { target: { value: "-1" } });
    expect(props.onRateLimitDelayChange).toHaveBeenLastCalledWith(undefined);
  });
});
